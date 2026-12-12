//! Draggable floating per-drawing toolbar (color, line width, line style, lock, cross-timeframe
//! sync, single delete) and the exact numeric position editor, overlaid on the K-line canvas
//! whenever a drawing is selected.

use std::rc::Rc;

use delta_app::market_data::{
    ChartDrawing, DatasetKey, DrawingLineStyle, DrawingStyle, MAX_DRAWING_OPACITY_PCT,
    MIN_DRAWING_OPACITY_PCT,
};
use nsh_core::prelude::*;
use nsh_longbridge::{
    button, input, slider,
    theme::{semantic, theme},
    tooltip, ButtonVariant, PressEvent as LbPressEvent, Size as UiSize, SliderValue,
};

use crate::chart_page::drawings::{
    drawing_kind_label, format_utc_datetime_input, parse_utc_datetime_input, save_dataset_drawings,
};
use crate::chart_page::renderer::hex_to_hsla;
use crate::icons::{
    icon_check, icon_chevron_down, icon_chevron_up, icon_grip, icon_line_style_preview,
    icon_line_width_preview, icon_lock, icon_settings, icon_sync_tf, icon_trash, icon_unlock,
};
use crate::settings::{normalize_hex_color, INDICATOR_COLOR_PALETTE};
use crate::state::WorkspaceState;

/// Line width options (logical px) offered by the floating toolbar (`1px..=4px`).
pub const DRAWING_WIDTH_CHOICES: [f32; 4] = [1.0, 2.0, 3.0, 4.0];
/// 10x8 color matrix (Row 0: 10 grayscales, Row 1: 10 vivid base hues, Rows 2-7: 6 tint-to-shade levels).
pub const DRAWING_COLOR_MATRIX_COLS: usize = 10;
pub const DRAWING_COLOR_MATRIX_ROWS: usize = 8;
pub const DRAWING_COLOR_MATRIX: [&str; 80] = [
    // Row 0: 10 grayscale swatches (light -> dark)
    "#FFFFFF", "#EAECEF", "#D5D8DE", "#BFC4CC", "#A3AAB5", "#858D9A", "#666E7A", "#4A515C",
    "#2E333B", "#14171C", // Row 1: 10 vivid base hues
    "#DC2626", "#EA580C", "#FACC15", "#10B981", "#84CC16", "#06B6D4", "#3B82F6", "#4F46E5",
    "#A855F7", "#EC4899", // Row 2: very light tints
    "#FEE2E2", "#FFEDD5", "#FEF9C3", "#D1FAE5", "#ECFCCB", "#CFFAFE", "#DBEAFE", "#E0E7FF",
    "#F3E8FF", "#FCE7F3", // Row 3: light tints
    "#FCA5A5", "#FDBA74", "#FDE047", "#6EE7B7", "#BEF264", "#67E8F9", "#93C5FD", "#A5B4FC",
    "#D8B4FE", "#F9A8D4", // Row 4: medium-light tints
    "#F87171", "#FB923C", "#FBBF24", "#34D399", "#A3E635", "#22D3EE", "#60A5FA", "#818CF8",
    "#C084FC", "#F472B6", // Row 5: vivid-mid tones
    "#EF4444", "#F97316", "#EAB308", "#059669", "#65A30D", "#0891B2", "#2563EB", "#4338CA",
    "#9333EA", "#DB2777", // Row 6: deep shades
    "#B91C1C", "#C2410C", "#CA8A04", "#047857", "#4D7C0F", "#0E7490", "#1D4ED8", "#3730A3",
    "#7E22CE", "#BE185D", // Row 7: dark shades
    "#7F1D1D", "#7C2D12", "#713F12", "#064E3B", "#365314", "#164E63", "#1E3A8A", "#312E81",
    "#581C87", "#831843",
];
/// Warm orange accent tint used for active Lock & Sync Across Timeframes icons.
const ACTIVE_ICON_ORANGE: u32 = 0xF97316;
/// Approximate rendered size of the toolbar bar, used to clamp it inside the canvas.
pub const TOOLBAR_WIDTH: f32 = 340.0;
pub const TOOLBAR_HEIGHT: f32 = 38.0;
const TOOLBAR_TOP_MARGIN: f32 = 8.0;

/// Which inline popover of the floating toolbar is open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ToolbarPopover {
    #[default]
    None,
    Color,
    Width,
    Style,
    Settings,
}

/// Selector-safe token for a line width (`1`, `1.5`, `2`, ...).
pub fn width_token(width: f32) -> String {
    if (width - width.round()).abs() < 1e-3 {
        format!("{}", width.round() as i32)
    } else {
        format!("{:.1}", width)
    }
}

/// Default top-center toolbar position for a canvas of `canvas` size.
pub fn default_toolbar_pos(canvas: Size<Points>) -> (f32, f32) {
    clamp_toolbar_pos(
        ((canvas.width.0 - TOOLBAR_WIDTH) * 0.5, TOOLBAR_TOP_MARGIN),
        canvas,
    )
}

/// Clamp a toolbar position so the whole bar stays strictly inside the canvas bounds.
pub fn clamp_toolbar_pos(pos: (f32, f32), canvas: Size<Points>) -> (f32, f32) {
    let max_x = (canvas.width.0 - TOOLBAR_WIDTH).max(0.0);
    let max_y = (canvas.height.0 - TOOLBAR_HEIGHT).max(0.0);
    let x = if pos.0.is_finite() { pos.0 } else { 0.0 };
    let y = if pos.1.is_finite() { pos.1 } else { 0.0 };
    (x.clamp(0.0, max_x), y.clamp(0.0, max_y))
}

/// Text drafts of the exact numeric position editor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExactPositionForm {
    pub price: String,
    pub label: String,
    pub start_price: String,
    pub start_time: String,
    pub end_price: String,
    pub end_time: String,
}

fn plain_price(value: f64) -> String {
    if value.is_finite() {
        format!("{value}")
    } else {
        String::new()
    }
}

impl ExactPositionForm {
    /// Prefill the editor from `drawing`'s current coordinates.
    pub fn from_drawing(drawing: &ChartDrawing) -> Self {
        match drawing {
            ChartDrawing::HorizontalLine { price, label, .. } => Self {
                price: plain_price(*price),
                label: label.clone().unwrap_or_default(),
                ..Self::default()
            },
            ChartDrawing::TrendLine {
                start_time_ms,
                start_price,
                end_time_ms,
                end_price,
                ..
            }
            | ChartDrawing::MeasureRange {
                start_time_ms,
                start_price,
                end_time_ms,
                end_price,
                ..
            } => Self {
                start_price: plain_price(*start_price),
                start_time: format_utc_datetime_input(*start_time_ms),
                end_price: plain_price(*end_price),
                end_time: format_utc_datetime_input(*end_time_ms),
                ..Self::default()
            },
        }
    }
}

fn parse_positive_price(raw: &str, field: &str) -> Result<f64, String> {
    let cleaned = raw.trim().replace([',', ' '], "");
    match cleaned.parse::<f64>() {
        Ok(v) if v.is_finite() && v > 0.0 => Ok(v),
        _ => Err(format!("{field}必须是大于 0 的数字")),
    }
}

fn parse_time(raw: &str, field: &str) -> Result<i64, String> {
    parse_utc_datetime_input(raw).ok_or_else(|| format!("{field}格式应为 YYYY-MM-DD HH:MM（UTC）"))
}

/// Validate `form` and return `drawing` moved to the exact typed coordinates.
pub fn apply_exact_position(
    drawing: &ChartDrawing,
    form: &ExactPositionForm,
) -> Result<ChartDrawing, String> {
    let mut next = drawing.clone();
    match &mut next {
        ChartDrawing::HorizontalLine { price, label, .. } => {
            *price = parse_positive_price(&form.price, "价格")?;
            let trimmed = form.label.trim();
            *label = (!trimmed.is_empty()).then(|| trimmed.to_string());
        }
        ChartDrawing::TrendLine {
            start_time_ms,
            start_price,
            end_time_ms,
            end_price,
            ..
        }
        | ChartDrawing::MeasureRange {
            start_time_ms,
            start_price,
            end_time_ms,
            end_price,
            ..
        } => {
            *start_price = parse_positive_price(&form.start_price, "起点价格")?;
            *start_time_ms = parse_time(&form.start_time, "起点时间")?;
            *end_price = parse_positive_price(&form.end_price, "终点价格")?;
            *end_time_ms = parse_time(&form.end_time, "终点时间")?;
        }
    }
    Ok(next)
}

/// Shared signals the floating toolbar reads and mutates (all `Copy`).
#[derive(Clone, Copy)]
pub struct DrawingToolbarCtx {
    pub state: WorkspaceState,
    pub drawings: Signal<Vec<ChartDrawing>>,
    pub selected: Signal<Option<String>>,
    pub toolbar_pos: Signal<Option<(f32, f32)>>,
    pub popover: Signal<ToolbarPopover>,
    pub canvas_size: Signal<Size<Points>>,
    pub loaded_key: Signal<Option<DatasetKey>>,
    pub status: Signal<Option<Result<String, String>>>,
}

impl DrawingToolbarCtx {
    /// Persist the current drawing list (local + cross-timeframe synced) for the loaded dataset.
    pub fn persist(&self) {
        let Some(key) = self.loaded_key.get_untracked() else {
            return;
        };
        let result = self
            .drawings
            .with_untracked(|list| save_dataset_drawings(self.state, &key, list));
        if let Err(err) = result {
            self.status.set(Some(Err(format!("保存画线失败：{err}"))));
        }
    }

    /// The currently selected drawing (reactive).
    pub fn selected_drawing(&self) -> Option<ChartDrawing> {
        let id = self.selected.get()?;
        self.drawings
            .with(|list| list.iter().find(|d| d.id() == id).cloned())
    }

    /// The currently selected drawing (untracked).
    pub fn selected_drawing_untracked(&self) -> Option<ChartDrawing> {
        let id = self.selected.get_untracked()?;
        self.drawings
            .with_untracked(|list| list.iter().find(|d| d.id() == id).cloned())
    }

    /// Mutate the selected drawing in place and persist. Returns whether anything changed.
    pub fn update_selected(&self, mutate: impl FnOnce(&mut ChartDrawing)) -> bool {
        let Some(id) = self.selected.get_untracked() else {
            return false;
        };
        let mut changed = false;
        self.drawings.update(|list| {
            if let Some(d) = list.iter_mut().find(|d| d.id() == id) {
                let before = d.clone();
                mutate(d);
                changed = *d != before;
            }
        });
        if changed {
            self.persist();
        }
        changed
    }

    /// Replace the selected drawing with `next` (same id) and persist.
    pub fn replace_selected(&self, next: ChartDrawing) -> bool {
        self.update_selected(move |d| *d = next)
    }

    /// Delete only the selected drawing, clear the selection, and persist.
    pub fn delete_selected(&self) -> bool {
        let Some(id) = self.selected.get_untracked() else {
            return false;
        };
        let mut removed = false;
        self.drawings.update(|list| {
            let before = list.len();
            list.retain(|d| d.id() != id);
            removed = list.len() != before;
        });
        self.selected.set(None);
        self.popover.set(ToolbarPopover::None);
        if removed {
            self.persist();
        }
        removed
    }

    /// Toggle `which` popover (closing any other).
    pub fn toggle_popover(&self, which: ToolbarPopover) {
        let next = if self.popover.get_untracked() == which {
            ToolbarPopover::None
        } else {
            which
        };
        self.popover.set(next);
    }

    /// Resolved on-canvas toolbar position (user-dragged or default top-center), clamped.
    pub fn resolved_pos(&self) -> (f32, f32) {
        let canvas = self.canvas_size.get();
        match self.toolbar_pos.get() {
            Some(pos) => clamp_toolbar_pos(pos, canvas),
            None => default_toolbar_pos(canvas),
        }
    }

    fn resolved_pos_untracked(&self) -> (f32, f32) {
        let canvas = self.canvas_size.get_untracked();
        match self.toolbar_pos.get_untracked() {
            Some(pos) => clamp_toolbar_pos(pos, canvas),
            None => default_toolbar_pos(canvas),
        }
    }
}

/// Compact color palette (`INDICATOR_COLOR_PALETTE` swatches + editable `#RRGGBB` input).
/// Swatches get `test_id("{prefix}-swatch-{i}")`, the hex input `test_id("{prefix}-hex")`.
pub fn color_palette_picker(
    prefix: &str,
    current: Rc<dyn Fn() -> String>,
    on_pick: Rc<dyn Fn(String)>,
) -> AnyElement {
    let t = theme();
    let initial = current();
    let hex_draft: Signal<String> = signal(initial);
    let hex_error: Signal<bool> = signal(false);

    let mut swatches = view().flex().flex_row().flex_wrap().gap(px(4.0));
    for (i, hex) in INDICATOR_COLOR_PALETTE.iter().enumerate() {
        let hex = hex.to_string();
        let swatch_color = hex_to_hsla(&hex, color(t.color(semantic::PRIMARY)));
        let pick = on_pick.clone();
        let current_for_border = current.clone();
        let hex_for_border = hex.clone();
        let hex_for_press = hex.clone();
        swatches = swatches.child(
            button()
                .test_id(&format!("{prefix}-swatch-{i}"))
                .variant(ButtonVariant::Ghost)
                .size(UiSize::Xs)
                .icon_only(true)
                .accessibility_label(hex.clone())
                .on_press(move |_: &LbPressEvent| {
                    hex_draft.set(hex_for_press.clone());
                    hex_error.set(false);
                    pick(hex_for_press.clone());
                })
                .child(
                    view()
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded(px(4.0))
                        .bg(swatch_color)
                        .border(px(2.0))
                        .border_color(move || {
                            if current_for_border().eq_ignore_ascii_case(&hex_for_border) {
                                t.color(semantic::FOREGROUND)
                            } else {
                                t.color(semantic::BORDER)
                            }
                        }),
                ),
        );
    }

    let pick = on_pick.clone();
    let hex_input = input()
        .test_id(&format!("{prefix}-hex"))
        .size(UiSize::Sm)
        .value(move || Some(SharedString::from(hex_draft.get())))
        .placeholder(Some(SharedString::from("#RRGGBB")))
        .invalid(move || hex_error.get())
        .accessibility_label(Some(SharedString::from("自定义颜色")))
        .on_change(move |val: &String| {
            hex_draft.set(val.clone());
            match normalize_hex_color(val) {
                Some(norm) if val.trim().trim_start_matches('#').len() == 6 => {
                    hex_error.set(false);
                    pick(norm);
                }
                Some(_) => hex_error.set(false),
                None => hex_error.set(!val.trim().is_empty()),
            }
        });

    view()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(swatches)
        .child(hex_input)
        .into_element()
}

fn dropdown_chevron(ctx: DrawingToolbarCtx, which: ToolbarPopover) -> impl IntoElement {
    let t = theme();
    view()
        .flex()
        .items_center()
        .text_color(move || t.color(semantic::MUTED_FOREGROUND))
        .child(dynamic(move || {
            if ctx.popover.get() == which {
                icon_chevron_up(10.0).into_element()
            } else {
                icon_chevron_down(10.0).into_element()
            }
        }))
}

fn trigger_button(
    test_id: &'static str,
    label: &'static str,
    tip: &'static str,
    open: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> nsh_longbridge::ButtonElement {
    let open = Rc::new(open);
    let open_sel = open.clone();
    button()
        .test_id(test_id)
        .size(UiSize::Xs)
        .variant(move || {
            if open() {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            }
        })
        .selected(move || open_sel())
        .accessibility_label(label)
        .tooltip(tooltip().placement(Placement::Bottom).child(tip))
        .on_press(move |_: &LbPressEvent| on_press())
}

fn style_of(ctx: DrawingToolbarCtx) -> DrawingStyle {
    ctx.selected_drawing()
        .map(|d| d.style().clone())
        .unwrap_or_default()
}

fn toolbar_bar(ctx: DrawingToolbarCtx) -> impl IntoElement {
    let t = theme();
    let drag_origin: Signal<Option<(f32, f32)>> = signal(None);

    let handle = view()
        .test_id("drawing-float-drag-handle")
        .flex()
        .items_center()
        .justify_center()
        .w(px(18.0))
        .h(px(26.0))
        .rounded(px(4.0))
        .cursor(Cursor::Grab)
        .text_color(move || t.color(semantic::MUTED_FOREGROUND))
        .claim_touches(TouchClaim::on_start())
        .on_responder_grant(move |_e: &ResponderEvent| {
            drag_origin.set(Some(ctx.resolved_pos_untracked()));
        })
        .on_responder_move(move |e: &ResponderEvent| {
            let Some((x0, y0)) = drag_origin.get_untracked() else {
                return;
            };
            let canvas = ctx.canvas_size.get_untracked();
            let next =
                clamp_toolbar_pos((x0 + e.gesture.delta.x.0, y0 + e.gesture.delta.y.0), canvas);
            ctx.toolbar_pos.set(Some(next));
        })
        .on_responder_release(move |_e: &ResponderEvent| drag_origin.set(None))
        .on_responder_terminate(move |_e: &ResponderEvent| drag_origin.set(None))
        .child(icon_grip(14.0));

    let color_btn = trigger_button(
        "drawing-float-color",
        "画线颜色",
        "颜色",
        move || ctx.popover.get() == ToolbarPopover::Color,
        move || ctx.toggle_popover(ToolbarPopover::Color),
    )
    .child(
        view()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .child(
                view()
                    .w(px(18.0))
                    .h(px(18.0))
                    .rounded(px(4.0))
                    .border(px(1.0))
                    .border_color(move || t.color(semantic::BORDER))
                    .bg(move || {
                        let s = style_of(ctx);
                        hex_to_hsla(&s.color, color(t.color(semantic::PRIMARY)))
                            .opacity(s.opacity_alpha())
                    }),
            )
            .child(dropdown_chevron(ctx, ToolbarPopover::Color)),
    );

    let width_btn = trigger_button(
        "drawing-float-width",
        "线宽",
        "线宽",
        move || ctx.popover.get() == ToolbarPopover::Width,
        move || ctx.toggle_popover(ToolbarPopover::Width),
    )
    .child(
        view()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .child(dynamic(move || {
                icon_line_width_preview(style_of(ctx).line_width, 20.0).into_element()
            }))
            .child(text(move || format!("{}px", width_token(style_of(ctx).line_width))).text_xs())
            .child(dropdown_chevron(ctx, ToolbarPopover::Width)),
    );

    let style_btn = trigger_button(
        "drawing-float-style",
        "线型",
        "线型",
        move || ctx.popover.get() == ToolbarPopover::Style,
        move || ctx.toggle_popover(ToolbarPopover::Style),
    )
    .child(
        view()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .child(dynamic(move || {
                icon_line_style_preview(style_of(ctx).line_style, 22.0).into_element()
            }))
            .child(dropdown_chevron(ctx, ToolbarPopover::Style)),
    );

    let divider = view()
        .w(px(1.0))
        .h(px(18.0))
        .mx(px(2.0))
        .flex_shrink_0()
        .bg(move || t.color(semantic::BORDER));

    let lock_btn = button()
        .test_id("drawing-float-lock")
        .size(UiSize::Xs)
        .variant(ButtonVariant::Ghost)
        .icon_only(true)
        .selected(move || style_of(ctx).locked)
        .accessibility_label("锁定")
        .tooltip(tooltip().placement(Placement::Bottom).child(text(move || {
            if style_of(ctx).locked {
                "解锁"
            } else {
                "锁定"
            }
        })))
        .on_press(move |_: &LbPressEvent| {
            ctx.update_selected(|d| {
                let style = d.style_mut();
                style.locked = !style.locked;
            });
        })
        .child(
            view()
                .flex()
                .items_center()
                .justify_center()
                .text_color(move || {
                    if style_of(ctx).locked {
                        Hsla::from(rgb(ACTIVE_ICON_ORANGE))
                    } else {
                        color(t.color(semantic::FOREGROUND))
                    }
                })
                .child(dynamic(move || {
                    if style_of(ctx).locked {
                        icon_lock(15.0).into_element()
                    } else {
                        icon_unlock(15.0).into_element()
                    }
                })),
        );

    let sync_btn = button()
        .test_id("drawing-float-sync")
        .size(UiSize::Xs)
        .variant(ButtonVariant::Ghost)
        .icon_only(true)
        .selected(move || style_of(ctx).sync_all_timeframes)
        .accessibility_label("同步到其他周期")
        .tooltip(
            tooltip()
                .placement(Placement::Bottom)
                .child("同步到其他周期"),
        )
        .on_press(move |_: &LbPressEvent| {
            ctx.update_selected(|d| {
                let style = d.style_mut();
                style.sync_all_timeframes = !style.sync_all_timeframes;
            });
        })
        .child(
            view()
                .flex()
                .items_center()
                .justify_center()
                .text_color(move || {
                    if style_of(ctx).sync_all_timeframes {
                        Hsla::from(rgb(ACTIVE_ICON_ORANGE))
                    } else {
                        color(t.color(semantic::FOREGROUND))
                    }
                })
                .child(icon_sync_tf(15.0)),
        );

    let delete_btn = trigger_button(
        "drawing-float-delete",
        "删除",
        "删除",
        || false,
        move || {
            ctx.delete_selected();
        },
    )
    .icon_only(true)
    .child(icon_trash(15.0));

    let settings_btn = trigger_button(
        "drawing-float-settings",
        "设置",
        "设置",
        move || ctx.popover.get() == ToolbarPopover::Settings,
        move || ctx.toggle_popover(ToolbarPopover::Settings),
    )
    .icon_only(true)
    .child(icon_settings(15.0));

    view()
        .flex()
        .flex_row()
        .items_center()
        .h(px(TOOLBAR_HEIGHT))
        .px(px(6.0))
        .gap(px(2.0))
        .rounded(px(8.0))
        .border(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .bg(move || t.color(semantic::CARD))
        .shadow_md()
        .child(handle)
        .child(color_btn)
        .child(width_btn)
        .child(style_btn)
        .child(divider)
        .child(lock_btn)
        .child(sync_btn)
        .child(delete_btn)
        .child(settings_btn)
}

fn width_popover(ctx: DrawingToolbarCtx) -> AnyElement {
    let mut col = view()
        .test_id("drawing-width-popover")
        .flex()
        .flex_col()
        .w(px(124.0))
        .gap(px(2.0));
    for w in DRAWING_WIDTH_CHOICES {
        let token = width_token(w);
        col = col.child(
            button()
                .test_id(&format!("drawing-width-{token}"))
                .size(UiSize::Xs)
                .w_full()
                .justify_start()
                .variant(move || {
                    if (style_of(ctx).line_width - w).abs() < 1e-3 {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    }
                })
                .selected(move || (style_of(ctx).line_width - w).abs() < 1e-3)
                .accessibility_label(format!("{token}px"))
                .on_press(move |_: &LbPressEvent| {
                    ctx.update_selected(|d| d.style_mut().line_width = w);
                    ctx.popover.set(ToolbarPopover::None);
                })
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .w_full()
                        .gap(px(8.0))
                        .child(
                            view()
                                .w(px(14.0))
                                .h(px(14.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .child(dynamic(move || {
                                    if (style_of(ctx).line_width - w).abs() < 1e-3 {
                                        icon_check(13.0).into_element()
                                    } else {
                                        view().into_element()
                                    }
                                })),
                        )
                        .child(
                            view()
                                .flex_1()
                                .flex()
                                .items_center()
                                .child(icon_line_width_preview(w, 36.0)),
                        )
                        .child(text(format!("{token}px")).text_xs().flex_shrink_0()),
                ),
        );
    }
    col.into_element()
}

fn style_popover(ctx: DrawingToolbarCtx) -> AnyElement {
    let mut col = view()
        .test_id("drawing-style-popover")
        .flex()
        .flex_col()
        .w(px(108.0))
        .gap(px(2.0));
    for ls in DrawingLineStyle::ALL {
        col = col.child(
            button()
                .test_id(&format!("drawing-style-{}", ls.as_str()))
                .size(UiSize::Xs)
                .w_full()
                .justify_start()
                .variant(move || {
                    if style_of(ctx).line_style == ls {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    }
                })
                .selected(move || style_of(ctx).line_style == ls)
                .accessibility_label(ls.label())
                .on_press(move |_: &LbPressEvent| {
                    ctx.update_selected(|d| d.style_mut().line_style = ls);
                    ctx.popover.set(ToolbarPopover::None);
                })
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .w_full()
                        .gap(px(8.0))
                        .child(
                            view()
                                .w(px(14.0))
                                .h(px(14.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .child(dynamic(move || {
                                    if style_of(ctx).line_style == ls {
                                        icon_check(13.0).into_element()
                                    } else {
                                        view().into_element()
                                    }
                                })),
                        )
                        .child(
                            view()
                                .flex_1()
                                .flex()
                                .items_center()
                                .child(icon_line_style_preview(ls, 64.0)),
                        ),
                ),
        );
    }
    col.into_element()
}

fn color_popover(ctx: DrawingToolbarCtx) -> AnyElement {
    let t = theme();
    let initial_hex = ctx
        .selected_drawing_untracked()
        .map(|d| d.style().color.clone())
        .unwrap_or_else(|| DrawingStyle::default().color);
    let hex_draft: Signal<String> = signal(initial_hex);
    let hex_error: Signal<bool> = signal(false);

    let mut matrix = view().flex().flex_col().gap(px(4.0));
    for row_idx in 0..DRAWING_COLOR_MATRIX_ROWS {
        let mut row_view = view().flex().flex_row().gap(px(4.0));
        if row_idx == 0 {
            row_view = row_view.mb(px(2.0));
        }
        for col_idx in 0..DRAWING_COLOR_MATRIX_COLS {
            let idx = row_idx * DRAWING_COLOR_MATRIX_COLS + col_idx;
            let hex = DRAWING_COLOR_MATRIX[idx].to_string();
            let swatch_color = hex_to_hsla(&hex, color(t.color(semantic::PRIMARY)));
            let hex_for_border = hex.clone();
            let hex_for_press = hex.clone();
            row_view = row_view.child(
                button()
                    .test_id(&format!("drawing-color-swatch-{idx}"))
                    .variant(ButtonVariant::Ghost)
                    .size(UiSize::Xs)
                    .icon_only(true)
                    .w(px(20.0))
                    .h(px(20.0))
                    .min_w(px(20.0))
                    .min_h(px(20.0))
                    .p(px(0.0))
                    .rounded(px(4.0))
                    .accessibility_label(hex)
                    .on_press(move |_: &LbPressEvent| {
                        hex_draft.set(hex_for_press.clone());
                        hex_error.set(false);
                        ctx.update_selected(|d| d.style_mut().color = hex_for_press.clone());
                    })
                    .child(
                        view()
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded(px(4.0))
                            .bg(swatch_color)
                            .border(px(2.0))
                            .border_color(move || {
                                if style_of(ctx).color.eq_ignore_ascii_case(&hex_for_border) {
                                    t.color(semantic::FOREGROUND)
                                } else {
                                    t.color(semantic::BORDER).opacity(0.4)
                                }
                            }),
                    ),
            );
        }
        matrix = matrix.child(row_view);
    }

    let hex_row = view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(
            text("HEX")
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(
            view().flex_1().min_w(px(0.0)).child(
                input()
                    .test_id("drawing-color-hex")
                    .size(UiSize::Sm)
                    .value(move || Some(SharedString::from(hex_draft.get())))
                    .placeholder(Some(SharedString::from("#RRGGBB")))
                    .invalid(move || hex_error.get())
                    .accessibility_label(Some(SharedString::from("自定义颜色")))
                    .on_change(move |val: &String| {
                        hex_draft.set(val.clone());
                        match normalize_hex_color(val) {
                            Some(norm) if val.trim().trim_start_matches('#').len() == 6 => {
                                hex_error.set(false);
                                ctx.update_selected(|d| d.style_mut().color = norm.clone());
                            }
                            Some(_) => hex_error.set(false),
                            None => hex_error.set(!val.trim().is_empty()),
                        }
                    }),
            ),
        );

    let opacity_section = view()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            text("透明度 (%)")
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    view().flex_1().min_w(px(0.0)).child(
                        slider()
                            .test_id("drawing-opacity-slider")
                            .min(f64::from(MIN_DRAWING_OPACITY_PCT))
                            .max(f64::from(MAX_DRAWING_OPACITY_PCT))
                            .step(1.0)
                            .accessibility_label("透明度")
                            .value(move || {
                                Some(SliderValue::Single(f64::from(style_of(ctx).opacity_pct)))
                            })
                            .on_change(move |v: &SliderValue| {
                                let pct = (v.end().round() as i32).clamp(
                                    i32::from(MIN_DRAWING_OPACITY_PCT),
                                    i32::from(MAX_DRAWING_OPACITY_PCT),
                                ) as u8;
                                ctx.update_selected(|d| d.style_mut().opacity_pct = pct);
                            }),
                    ),
                )
                .child(
                    view()
                        .test_id("drawing-opacity-value")
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_w(px(46.0))
                        .h(px(24.0))
                        .px(px(6.0))
                        .rounded(px(4.0))
                        .border(px(1.0))
                        .border_color(move || t.color(semantic::BORDER))
                        .bg(move || t.color(semantic::BACKGROUND))
                        .child(
                            text(move || format!("{}%", style_of(ctx).opacity_pct))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || t.color(semantic::FOREGROUND)),
                        ),
                ),
        );

    view()
        .test_id("drawing-color-popover")
        .flex()
        .flex_col()
        .w(px(236.0))
        .gap(px(8.0))
        .child(matrix)
        .child(hex_row)
        .child(
            view()
                .w_full()
                .h(px(1.0))
                .bg(move || t.color(semantic::BORDER)),
        )
        .child(opacity_section)
        .into_element()
}

fn labeled_input(
    label: &'static str,
    test_id: &'static str,
    placeholder: &'static str,
    draft: Signal<String>,
) -> impl IntoElement {
    let t = theme();
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            text(label)
                .text_xs()
                .w(px(78.0))
                .flex_shrink_0()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(
            view().flex_1().min_w(px(0.0)).child(
                input()
                    .test_id(test_id)
                    .size(UiSize::Sm)
                    .value(move || Some(SharedString::from(draft.get())))
                    .placeholder(Some(SharedString::from(placeholder)))
                    .accessibility_label(Some(SharedString::from(label)))
                    .on_change(move |val: &String| draft.set(val.clone())),
            ),
        )
}

fn settings_popover(ctx: DrawingToolbarCtx) -> AnyElement {
    let t = theme();
    let Some(drawing) = ctx.selected_drawing_untracked() else {
        return view().into_element();
    };
    let form = ExactPositionForm::from_drawing(&drawing);
    let price = signal(form.price);
    let label = signal(form.label);
    let start_price = signal(form.start_price);
    let start_time = signal(form.start_time);
    let end_price = signal(form.end_price);
    let end_time = signal(form.end_time);
    let error: Signal<Option<String>> = signal(None);

    let fields: AnyElement = match drawing {
        ChartDrawing::HorizontalLine { .. } => view()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(labeled_input(
                "价格",
                "drawing-pos-price",
                "例如 46800",
                price,
            ))
            .child(labeled_input("标签", "drawing-pos-label", "可选", label))
            .into_element(),
        _ => view()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(labeled_input(
                "起点价格",
                "drawing-pos-start-price",
                "价格",
                start_price,
            ))
            .child(labeled_input(
                "起点时间 UTC",
                "drawing-pos-start-time",
                "YYYY-MM-DD HH:MM",
                start_time,
            ))
            .child(labeled_input(
                "终点价格",
                "drawing-pos-end-price",
                "价格",
                end_price,
            ))
            .child(labeled_input(
                "终点时间 UTC",
                "drawing-pos-end-time",
                "YYYY-MM-DD HH:MM",
                end_time,
            ))
            .into_element(),
    };

    let apply = move || {
        let Some(current) = ctx.selected_drawing_untracked() else {
            return;
        };
        let form = ExactPositionForm {
            price: price.get_untracked(),
            label: label.get_untracked(),
            start_price: start_price.get_untracked(),
            start_time: start_time.get_untracked(),
            end_price: end_price.get_untracked(),
            end_time: end_time.get_untracked(),
        };
        match apply_exact_position(&current, &form) {
            Ok(next) => {
                error.set(None);
                ctx.replace_selected(next);
                ctx.popover.set(ToolbarPopover::None);
            }
            Err(msg) => error.set(Some(msg)),
        }
    };

    view()
        .test_id("drawing-settings-popover")
        .flex()
        .flex_col()
        .w(px(300.0))
        .gap(px(8.0))
        .child(
            text(format!("{} · 精确位置", drawing_kind_label(&drawing)))
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || t.color(semantic::FOREGROUND)),
        )
        .child(fields)
        .child(when(
            move || error.get().is_some(),
            move || {
                text(move || error.get().unwrap_or_default())
                    .test_id("drawing-pos-error")
                    .text_xs()
                    .text_color(move || t.color(semantic::DESTRUCTIVE))
            },
        ))
        .child(
            view().flex().flex_row().justify_end().child(
                button()
                    .test_id("drawing-pos-apply")
                    .size(UiSize::Sm)
                    .variant(ButtonVariant::Default)
                    .on_press(move |_: &LbPressEvent| apply())
                    .child("应用"),
            ),
        )
        .into_element()
}

/// Floating per-drawing toolbar overlaid on the canvas wrapper while a drawing is selected.
pub fn drawing_floating_toolbar(ctx: DrawingToolbarCtx) -> impl IntoElement {
    let t = theme();
    when(
        move || ctx.selected_drawing().is_some(),
        move || {
            let popover_panel = dynamic(move || {
                let (offset_x, panel) = match ctx.popover.get() {
                    ToolbarPopover::None => return view().into_element(),
                    ToolbarPopover::Color => (20.0_f32, untracked(|| color_popover(ctx))),
                    ToolbarPopover::Width => (68.0_f32, untracked(|| width_popover(ctx))),
                    ToolbarPopover::Style => (136.0_f32, untracked(|| style_popover(ctx))),
                    ToolbarPopover::Settings => (28.0_f32, untracked(|| settings_popover(ctx))),
                };
                view()
                    .mt(px(4.0))
                    .ml(px(offset_x))
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .border(px(1.0))
                    .border_color(move || t.color(semantic::BORDER))
                    .bg(move || t.color(semantic::CARD))
                    .shadow_md()
                    .child(panel)
                    .into_element()
            });
            view()
                .test_id("drawing-floating-toolbar")
                .absolute()
                .left(move || px(ctx.resolved_pos().0))
                .top(move || px(ctx.resolved_pos().1))
                .flex()
                .flex_col()
                .items_start()
                .child(toolbar_bar(ctx))
                .child(popover_panel)
        },
    )
}
