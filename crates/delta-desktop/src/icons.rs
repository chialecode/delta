//! Pure inline Lucide-style SVG icon helpers using `stroke="currentColor"` so every icon
//! inherits parent foreground color and adapts automatically across light/dark themes and active states.

use delta_app::market_data::DrawingLineStyle;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::{px, svg, IntoElement, Styled};

pub const ICON_CANDLESTICK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 5v4"/><rect width="4" height="6" x="7" y="9" rx="1"/><path d="M9 15v2"/><path d="M17 3v2"/><rect width="4" height="8" x="15" y="5" rx="1"/><path d="M17 13v3"/><path d="M3 3v16a2 2 0 0 0 2 2h16"/></svg>"#;

pub const ICON_DATABASE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5v14a9 3 0 0 0 18 0V5"/><path d="M3 12a9 3 0 0 0 18 0"/></svg>"#;

pub const ICON_SLIDERS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="21" x2="14" y1="4" y2="4"/><line x1="10" x2="3" y1="4" y2="4"/><line x1="21" x2="12" y1="12" y2="12"/><line x1="8" x2="3" y1="12" y2="12"/><line x1="21" x2="16" y1="20" y2="20"/><line x1="12" x2="3" y1="20" y2="20"/><line x1="14" x2="14" y1="2" y2="6"/><line x1="8" x2="8" y1="10" y2="14"/><line x1="16" x2="16" y1="18" y2="22"/></svg>"#;

pub const ICON_ACTIVITY: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2"/></svg>"#;

pub const ICON_STORAGE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="22" x2="2" y1="12" y2="12"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/><line x1="6" x2="6.01" y1="16" y2="16"/><line x1="10" x2="10.01" y1="16" y2="16"/></svg>"#;

pub const ICON_LAYERS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z"/><path d="m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65"/><path d="m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65"/></svg>"#;

pub const ICON_SETTINGS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>"#;

pub const ICON_SUN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/></svg>"#;

pub const ICON_MOON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>"#;

pub const ICON_MONITOR: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/></svg>"#;

pub const ICON_PANEL_RIGHT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/></svg>"#;

pub const ICON_REFRESH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/></svg>"#;

pub const ICON_DOWNLOAD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/></svg>"#;

pub const ICON_TRASH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/></svg>"#;

pub const ICON_CLOSE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;

pub const ICON_CHART_INFO: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>"#;

pub const ICON_CURSOR: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4.037 4.688a.495.495 0 0 1 .651-.651l16 6.5a.5.5 0 0 1-.063.947l-6.124 1.58a2 2 0 0 0-1.438 1.435l-1.579 6.126a.5.5 0 0 1-.947.063z"/></svg>"#;

pub const ICON_HLINE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="3" x2="9.5" y1="12" y2="12"/><line x1="14.5" x2="21" y1="12" y2="12"/><circle cx="12" cy="12" r="2.5"/></svg>"#;

pub const ICON_TRENDLINE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="5" cy="18" r="2"/><circle cx="19" cy="6" r="2"/><line x1="6.5" x2="17.5" y1="16.7" y2="7.3"/></svg>"#;

pub const ICON_RULER: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21.3 15.3a2.4 2.4 0 0 1 0 3.4l-2.6 2.6a2.4 2.4 0 0 1-3.4 0L2.7 8.7a2.41 2.41 0 0 1 0-3.4l2.6-2.6a2.41 2.41 0 0 1 3.4 0Z"/><path d="m14.5 12.5 2-2"/><path d="m11.5 9.5 2-2"/><path d="m8.5 6.5 2-2"/><path d="m17.5 15.5 2-2"/></svg>"#;

pub const ICON_UNDO: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 14 4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11"/></svg>"#;

pub const ICON_PANEL_LEFT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18"/></svg>"#;

pub const ICON_INDICATOR: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="22 7 13.5 15.5 8.5 10.5 2 17"/><polyline points="16 7 22 7 22 13"/></svg>"#;

pub const ICON_GRIP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="9" cy="12" r="1"/><circle cx="9" cy="5" r="1"/><circle cx="9" cy="19" r="1"/><circle cx="15" cy="12" r="1"/><circle cx="15" cy="5" r="1"/><circle cx="15" cy="19" r="1"/></svg>"#;

pub const ICON_LOCK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></svg>"#;

pub const ICON_UNLOCK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 9.9-1"/></svg>"#;

pub const ICON_SYNC_TF: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="4" y1="21" x2="4" y2="15"/><line x1="9" y1="21" x2="9" y2="12"/><line x1="14" y1="21" x2="14" y2="17"/><line x1="19" y1="21" x2="19" y2="13"/><path d="M12 11 L19 4 L21 6 L14 13 L11 14 Z"/></svg>"#;

pub const ICON_ROTATE_CCW: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/></svg>"#;

pub const ICON_PLUS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"#;

pub const ICON_CHEVRON_LEFT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m15 18-6-6 6-6"/></svg>"#;

pub const ICON_CHEVRON_DOWN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;

pub const ICON_CHEVRON_UP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>"#;

pub const ICON_CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#;

/// Render an inline SVG icon sized to `size_px x size_px`.
pub fn svg_icon(markup: &'static str, size_px: f32) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
}

pub fn icon_candlestick(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_CANDLESTICK, size_px)
}

pub fn icon_database(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_DATABASE, size_px)
}

pub fn icon_sliders(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_SLIDERS, size_px)
}

pub fn icon_activity(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_ACTIVITY, size_px)
}

pub fn icon_storage(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_STORAGE, size_px)
}

pub fn icon_layers(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_LAYERS, size_px)
}

pub fn icon_settings(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_SETTINGS, size_px)
}

pub fn icon_sun(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_SUN, size_px)
}

pub fn icon_moon(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_MOON, size_px)
}

pub fn icon_monitor(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_MONITOR, size_px)
}

pub fn icon_panel_right(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_PANEL_RIGHT, size_px)
}

pub fn icon_refresh(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_REFRESH, size_px)
}

pub fn icon_download(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_DOWNLOAD, size_px)
}

pub fn icon_trash(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_TRASH, size_px)
}

pub fn icon_close(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_CLOSE, size_px)
}

pub fn icon_chart_info(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_CHART_INFO, size_px)
}

pub fn icon_cursor(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_CURSOR, size_px)
}

pub fn icon_hline(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_HLINE, size_px)
}

pub fn icon_trendline(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_TRENDLINE, size_px)
}

pub fn icon_ruler(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_RULER, size_px)
}

pub fn icon_undo(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_UNDO, size_px)
}

pub fn icon_panel_left(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_PANEL_LEFT, size_px)
}

pub fn icon_indicator(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_INDICATOR, size_px)
}

pub fn icon_grip(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_GRIP, size_px)
}

pub fn icon_lock(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_LOCK, size_px)
}

pub fn icon_unlock(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_UNLOCK, size_px)
}

pub fn icon_sync_tf(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_SYNC_TF, size_px)
}

pub fn icon_rotate_ccw(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_ROTATE_CCW, size_px)
}

pub fn icon_plus(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_PLUS, size_px)
}

pub fn icon_chevron_left(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_CHEVRON_LEFT, size_px)
}

pub fn icon_chevron_down(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_CHEVRON_DOWN, size_px)
}

pub fn icon_chevron_up(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_CHEVRON_UP, size_px)
}

pub fn icon_check(size_px: f32) -> impl IntoElement {
    svg_icon(ICON_CHECK, size_px)
}

/// Visual horizontal line preview SVG matching an exact stroke thickness (`width_px`).
pub fn icon_line_width_preview(width_px: f32, length_px: f32) -> impl IntoElement {
    let stroke_w = if width_px.is_finite() {
        width_px.clamp(0.5, 8.0)
    } else {
        1.5
    };
    let w = if length_px.is_finite() {
        length_px.max(8.0)
    } else {
        20.0
    };
    let h = 12.0_f32;
    let markup = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" fill="none"><line x1="0" y1="6" x2="{w}" y2="6" stroke="currentColor" stroke-width="{stroke_w:.2}" stroke-linecap="butt"/></svg>"#
    );
    svg(ImageSrc::svg_markup(&markup))
        .w(px(w))
        .h(px(h))
        .flex_shrink_0()
}

/// Visual horizontal line preview SVG showing the exact dash pattern of `style`.
pub fn icon_line_style_preview(style: DrawingLineStyle, length_px: f32) -> impl IntoElement {
    let w = if length_px.is_finite() {
        length_px.max(12.0)
    } else {
        22.0
    };
    let h = 12.0_f32;
    let dash_attr = match style {
        DrawingLineStyle::Solid => "",
        DrawingLineStyle::Dashed => r#" stroke-dasharray="7 3""#,
        DrawingLineStyle::Dotted => r#" stroke-dasharray="3 2.5""#,
        DrawingLineStyle::DashDot => r#" stroke-dasharray="7 2.5 2 2.5""#,
        DrawingLineStyle::DashDotDot => r#" stroke-dasharray="7 2.5 2 2 2 2.5""#,
    };
    let markup = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" fill="none"><line x1="0" y1="6" x2="{w}" y2="6" stroke="currentColor" stroke-width="2" stroke-linecap="butt"{dash_attr}/></svg>"#
    );
    svg(ImageSrc::svg_markup(&markup))
        .w(px(w))
        .h(px(h))
        .flex_shrink_0()
}

#[cfg(test)]
mod tests {
    use super::*;
    use delta_app::count_visible_windows_for_current_process;
    use nsh_core::prelude::*;
    use nsh_engine::{EngineConfig, Root};
    use nsh_testing::Headless;

    #[component]
    fn IconGalleryProbe() -> impl IntoElement {
        view()
            .test_id("delta-icon-gallery-probe")
            .flex()
            .flex_row()
            .child(icon_candlestick(18.0))
            .child(icon_database(18.0))
            .child(icon_sliders(18.0))
            .child(icon_activity(18.0))
            .child(icon_storage(18.0))
            .child(icon_layers(18.0))
            .child(icon_settings(18.0))
            .child(icon_sun(18.0))
            .child(icon_moon(18.0))
            .child(icon_monitor(18.0))
            .child(icon_panel_right(18.0))
            .child(icon_refresh(18.0))
            .child(icon_download(18.0))
            .child(icon_trash(18.0))
            .child(icon_close(18.0))
            .child(icon_chart_info(18.0))
            .child(icon_cursor(18.0))
            .child(icon_hline(18.0))
            .child(icon_trendline(18.0))
            .child(icon_ruler(18.0))
            .child(icon_undo(18.0))
            .child(icon_panel_left(18.0))
            .child(icon_indicator(18.0))
            .child(icon_grip(18.0))
            .child(icon_lock(18.0))
            .child(icon_unlock(18.0))
            .child(icon_sync_tf(18.0))
            .child(icon_rotate_ccw(18.0))
            .child(icon_plus(18.0))
            .child(icon_chevron_left(18.0))
            .child(icon_chevron_down(18.0))
            .child(icon_chevron_up(18.0))
            .child(icon_check(18.0))
            .child(icon_line_width_preview(1.0, 20.0))
            .child(icon_line_width_preview(4.0, 36.0))
            .child(icon_line_style_preview(DrawingLineStyle::Solid, 22.0))
            .child(icon_line_style_preview(DrawingLineStyle::Dashed, 64.0))
            .child(icon_line_style_preview(DrawingLineStyle::Dotted, 64.0))
            .child(icon_line_style_preview(DrawingLineStyle::DashDot, 64.0))
            .child(icon_line_style_preview(DrawingLineStyle::DashDotDot, 64.0))
    }

    #[test]
    fn all_svg_icons_mount_cleanly_headless() {
        let mut app = Headless::start(EngineConfig::new(Root::of::<IconGalleryProbe>()))
            .expect("headless NSH engine starts");
        app.wait_for("id:delta-icon-gallery-probe")
            .expect("icon gallery mounts");
        assert_eq!(count_visible_windows_for_current_process(), 0);
    }
}
