//! DELTA desktop visual theme: layered Light (cool-white) and Dark (deep slate-navy) palettes
//! with hairline borders, vibrant blue primary actions, semantic simulation/AI accents, and
//! tabular monospace numerals for financial figures.
//!
//! Only presentation tokens live here; financial up/down colors always route through
//! [`crate::MarketColorConvention`] paired with explicit signs and direction words.

use gpui_kit::component::theme::{ActiveTheme as _, Theme, ThemeMode};
use gpui_kit::{px, rgb, App, Global, Hsla, SharedString};
use serde::{Deserialize, Serialize};

use crate::i18n::{I18nCatalog, Locale};

/// Fixed shell metrics shared by the workbench chrome.
pub const TOOLBAR_HEIGHT: f32 = 44.;
pub const NAV_RAIL_WIDTH: f32 = 64.;
pub const STATUS_BAR_HEIGHT: f32 = 26.;
pub const PANEL_HEADER_HEIGHT: f32 = 40.;

/// Preferred UI sans-serif family when installed (`gpui-kit` keeps `.SystemUIFont` otherwise).
pub const PREFERRED_UI_FONT_FAMILIES: &[&str] = &["Inter"];

/// Preferred monospace families in priority order; DirectWrite provides CJK fallback once loaded.
pub const PREFERRED_MONO_FONT_FAMILIES: &[&str] = &["JetBrains Mono", "Cascadia Mono", "Consolas"];

/// User-selected workbench color theme persisted in `settings/layout.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    Light,
    Dark,
}

impl ThemePreference {
    pub fn is_dark(&self) -> bool {
        matches!(self, Self::Dark)
    }

    pub fn toggle(&self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dark" => Self::Dark,
            _ => Self::Light,
        }
    }

    pub fn to_theme_mode(&self) -> ThemeMode {
        match self {
            Self::Light => ThemeMode::Light,
            Self::Dark => ThemeMode::Dark,
        }
    }

    pub fn label(&self, locale: Locale) -> &'static str {
        match self {
            Self::Light => I18nCatalog::t(locale, "theme.light"),
            Self::Dark => I18nCatalog::t(locale, "theme.dark"),
        }
    }
}

#[derive(Clone)]
struct CachedInstalledFontNames(Vec<String>);

impl Global for CachedInstalledFontNames {}

fn installed_font_names(cx: &mut App) -> Vec<String> {
    if let Some(cached) = cx.try_global::<CachedInstalledFontNames>() {
        return cached.0.clone();
    }
    let names = cx.text_system().all_font_names();
    cx.set_global(CachedInstalledFontNames(names.clone()));
    names
}

/// Select the first candidate present in `installed_families`, preserving `fallback` when none are
/// installed so GPUI never lays out text against a missing font family.
pub fn select_installed_font_family(
    candidates: &[&str],
    installed_families: &[String],
    fallback: &SharedString,
) -> SharedString {
    for candidate in candidates {
        if let Some(installed) = installed_families
            .iter()
            .find(|name| name.eq_ignore_ascii_case(candidate))
        {
            return SharedString::from(installed.clone());
        }
    }
    fallback.clone()
}

/// Resolve DELTA's `(font_family, mono_font_family)` pair against `installed_families` without
/// risking a GPUI missing-font panic.
pub fn resolve_delta_font_families(
    installed_families: &[String],
    default_ui_family: &SharedString,
    default_mono_family: &SharedString,
) -> (SharedString, SharedString) {
    (
        select_installed_font_family(
            PREFERRED_UI_FONT_FAMILIES,
            installed_families,
            default_ui_family,
        ),
        select_installed_font_family(
            PREFERRED_MONO_FONT_FAMILIES,
            installed_families,
            default_mono_family,
        ),
    )
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// Resolved mode-aware chrome tokens for custom surfaces and semantic accents.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromePalette {
    pub shell: Hsla,
    pub canvas: Hsla,
    pub surface: Hsla,
    pub hover: Hsla,
    pub text_secondary: Hsla,
    pub caption: Hsla,
    pub border_subtle: Hsla,
    pub ai_accent: Hsla,
    pub ai_accent_soft: Hsla,
    pub sim_accent: Hsla,
    pub sim_accent_soft: Hsla,
    pub blue: Hsla,
    pub blue_soft: Hsla,
    pub badge_success: (Hsla, Hsla),
    pub badge_info: (Hsla, Hsla),
    pub badge_warning: (Hsla, Hsla),
    pub badge_danger: (Hsla, Hsla),
    pub badge_neutral: (Hsla, Hsla),
}

impl ChromePalette {
    pub fn for_mode(is_dark: bool) -> Self {
        if is_dark {
            Self {
                shell: c(0x0F131A),
                canvas: c(0x131822),
                surface: c(0x19202C),
                hover: c(0x212A3B),
                text_secondary: c(0xCBD5E1),
                caption: c(0x8B98AE),
                border_subtle: c(0x1F2736),
                ai_accent: c(0x2DD4BF),
                ai_accent_soft: c(0x112A2A),
                sim_accent: c(0xFB923C),
                sim_accent_soft: c(0x2E1E12),
                blue: c(0x3B82F6),
                blue_soft: c(0x1B2C4A),
                badge_success: (c(0x34D399), c(0x123128)),
                badge_info: (c(0x60A5FA), c(0x1B2C4A)),
                badge_warning: (c(0xFBBF24), c(0x2E2411)),
                badge_danger: (c(0xF87171), c(0x361922)),
                badge_neutral: (c(0x94A3B8), c(0x212A3B)),
            }
        } else {
            Self {
                shell: c(0xF3F5F9),
                canvas: c(0xF7F9FC),
                surface: c(0xFFFFFF),
                hover: c(0xEEF2F7),
                text_secondary: c(0x4B5563),
                caption: c(0x6B7280),
                border_subtle: c(0xEEF1F6),
                ai_accent: c(0x0D9488),
                ai_accent_soft: c(0xECFEFA),
                sim_accent: c(0xF97316),
                sim_accent_soft: c(0xFFF7ED),
                blue: c(0x2563EB),
                blue_soft: c(0xEBF3FF),
                badge_success: (c(0x0E9F6E), c(0xE6F7F0)),
                badge_info: (c(0x2563EB), c(0xEBF3FF)),
                badge_warning: (c(0xB45309), c(0xFEF3C7)),
                badge_danger: (c(0xDC2626), c(0xFDECEE)),
                badge_neutral: (c(0x4B5563), c(0xEEF2F7)),
            }
        }
    }
}

/// Theme-aware shell and semantic surfaces complementing the `gpui-kit` token set.
pub struct Chrome;

impl Chrome {
    pub fn is_dark(cx: &App) -> bool {
        cx.theme().mode.is_dark()
    }

    pub fn palette(cx: &App) -> ChromePalette {
        ChromePalette::for_mode(Self::is_dark(cx))
    }

    /// Rail, toolbar and status bar background.
    pub fn shell(cx: &App) -> Hsla {
        Self::palette(cx).shell
    }

    /// Page workspace backdrop so elevated white/slate cards separate cleanly.
    pub fn canvas(cx: &App) -> Hsla {
        Self::palette(cx).canvas
    }

    /// Elevated card and panel surface.
    pub fn surface(cx: &App) -> Hsla {
        Self::palette(cx).surface
    }

    /// Hover / subtle elevated surface for rows and interactive buttons.
    pub fn hover(cx: &App) -> Hsla {
        Self::palette(cx).hover
    }

    /// Secondary body copy / descriptions.
    pub fn text_secondary(cx: &App) -> Hsla {
        Self::palette(cx).text_secondary
    }

    /// Muted metadata, captions and column headers (WCAG AA compliant).
    pub fn caption(cx: &App) -> Hsla {
        Self::palette(cx).caption
    }

    /// Subtle row / interior hairline border.
    pub fn border_subtle(cx: &App) -> Hsla {
        Self::palette(cx).border_subtle
    }

    /// Teal accent for AI assistant affordances.
    pub fn accent(cx: &App) -> Hsla {
        Self::palette(cx).ai_accent
    }

    /// Soft tinted fill behind active AI controls.
    pub fn accent_soft(cx: &App) -> Hsla {
        Self::palette(cx).ai_accent_soft
    }

    /// Explicit alias for the AI companion accent.
    pub fn ai_accent(cx: &App) -> Hsla {
        Self::accent(cx)
    }

    /// Explicit alias for the AI companion soft fill.
    pub fn ai_accent_soft(cx: &App) -> Hsla {
        Self::accent_soft(cx)
    }

    /// Warm amber-orange accent reserved for simulated training indicators.
    pub fn sim_accent(cx: &App) -> Hsla {
        Self::palette(cx).sim_accent
    }

    /// Soft tinted fill behind simulated training badges and callouts.
    pub fn sim_accent_soft(cx: &App) -> Hsla {
        Self::palette(cx).sim_accent_soft
    }

    /// Primary interactive blue accent.
    pub fn blue(cx: &App) -> Hsla {
        Self::palette(cx).blue
    }

    /// Soft active highlight tint for selected navigation, tabs, and filter pills.
    pub fn blue_soft(cx: &App) -> Hsla {
        Self::palette(cx).blue_soft
    }

    /// Soft-tinted semantic `(foreground, background)` pair for success / exact badges.
    pub fn badge_success(cx: &App) -> (Hsla, Hsla) {
        Self::palette(cx).badge_success
    }

    /// Soft-tinted semantic `(foreground, background)` pair for informational badges.
    pub fn badge_info(cx: &App) -> (Hsla, Hsla) {
        Self::palette(cx).badge_info
    }

    /// Soft-tinted semantic `(foreground, background)` pair for warning / partial badges.
    pub fn badge_warning(cx: &App) -> (Hsla, Hsla) {
        Self::palette(cx).badge_warning
    }

    /// Soft-tinted semantic `(foreground, background)` pair for danger / unavailable badges.
    pub fn badge_danger(cx: &App) -> (Hsla, Hsla) {
        Self::palette(cx).badge_danger
    }

    /// Neutral `(foreground, background)` pair for subtle metadata chips.
    pub fn badge_neutral(cx: &App) -> (Hsla, Hsla) {
        Self::palette(cx).badge_neutral
    }
}

/// Applies DELTA's default Light palette on top of the `gpui-kit` defaults.
pub fn apply_delta_theme(cx: &mut App) {
    apply_delta_theme_mode(ThemePreference::Light, cx);
}

/// Applies DELTA's layered Light or Dark palette onto `gpui-kit` and syncs the native Win32 frame.
pub fn apply_delta_theme_mode(mode: ThemePreference, cx: &mut App) {
    Theme::change(mode.to_theme_mode(), None, cx);
    let installed_fonts = installed_font_names(cx);
    Theme::update(cx, |theme| {
        let (ui_font, mono_font) = resolve_delta_font_families(
            &installed_fonts,
            &theme.font_family,
            &theme.mono_font_family,
        );
        theme.font_family = ui_font;
        theme.mono_font_family = mono_font;
        theme.font_size = px(15.);
        theme.mono_font_size = px(14.);
        theme.radius = px(6.);
        theme.radius_lg = px(8.);
        theme.shadow = false;

        match mode {
            ThemePreference::Light => apply_light_tokens(theme),
            ThemePreference::Dark => apply_dark_tokens(theme),
        }
    });
    crate::tray::sync_window_frame_theme(mode.is_dark());
}

fn apply_light_tokens(theme: &mut Theme) {
    theme.background = c(0xFFFFFF);
    theme.foreground = c(0x111827);
    theme.muted = c(0xF7F9FC);
    theme.muted_foreground = c(0x6B7280);
    theme.border = c(0xE4E9F2);
    theme.input = c(0xD8DEE9);
    theme.ring = c(0x2563EB);
    theme.selection = c(0xDBEAFE);
    theme.caret = c(0x111827);

    theme.group_box = c(0xFFFFFF);
    theme.group_box_foreground = c(0x111827);
    theme.popover = c(0xFFFFFF);
    theme.popover_foreground = c(0x111827);

    theme.primary = c(0x2563EB);
    theme.primary_hover = c(0x1D4ED8);
    theme.primary_active = c(0x1E40AF);
    theme.primary_foreground = c(0xFFFFFF);

    theme.button_primary = c(0x2563EB);
    theme.button_primary_hover = c(0x1D4ED8);
    theme.button_primary_active = c(0x1E40AF);
    theme.button_primary_foreground = c(0xFFFFFF);

    theme.secondary = c(0xEEF2F7);
    theme.secondary_hover = c(0xE2E8F0);
    theme.secondary_active = c(0xCBD5E1);
    theme.secondary_foreground = c(0x111827);

    theme.button = c(0xFFFFFF);
    theme.button_hover = c(0xF3F5F9);
    theme.button_active = c(0xE4E9F2);
    theme.button_foreground = c(0x111827);

    theme.button_secondary = c(0xEEF2F7);
    theme.button_secondary_hover = c(0xE2E8F0);
    theme.button_secondary_active = c(0xCBD5E1);
    theme.button_secondary_foreground = c(0x111827);

    theme.accent = c(0xEEF2F7);
    theme.accent_foreground = c(0x111827);

    theme.link = c(0x2563EB);
    theme.link_hover = c(0x1D4ED8);
    theme.link_active = c(0x1E40AF);

    theme.info = c(0x2563EB);
    theme.info_hover = c(0x1D4ED8);
    theme.info_active = c(0x1E40AF);
    theme.info_foreground = c(0xFFFFFF);
    theme.button_info = c(0x2563EB);
    theme.button_info_hover = c(0x1D4ED8);
    theme.button_info_active = c(0x1E40AF);
    theme.button_info_foreground = c(0xFFFFFF);

    theme.success = c(0x0E9F6E);
    theme.success_hover = c(0x0B875B);
    theme.success_active = c(0x08704B);
    theme.success_foreground = c(0xFFFFFF);
    theme.button_success = c(0x0E9F6E);
    theme.button_success_hover = c(0x0B875B);
    theme.button_success_active = c(0x08704B);
    theme.button_success_foreground = c(0xFFFFFF);

    theme.warning = c(0xD97706);
    theme.warning_hover = c(0xB45309);
    theme.warning_active = c(0x92400E);
    theme.warning_foreground = c(0xFFFFFF);
    theme.button_warning = c(0xD97706);
    theme.button_warning_hover = c(0xB45309);
    theme.button_warning_active = c(0x92400E);
    theme.button_warning_foreground = c(0xFFFFFF);

    theme.danger = c(0xDC2626);
    theme.danger_hover = c(0xB91C1C);
    theme.danger_active = c(0x991B1B);
    theme.danger_foreground = c(0xFFFFFF);
    theme.button_danger = c(0xDC2626);
    theme.button_danger_hover = c(0xB91C1C);
    theme.button_danger_active = c(0x991B1B);
    theme.button_danger_foreground = c(0xFFFFFF);

    theme.red = c(0xE5394D);
    theme.red_light = c(0xFDECEE);
    theme.green = c(0x0E9F6E);
    theme.green_light = c(0xE6F7F0);
    theme.blue = c(0x2563EB);
    theme.blue_light = c(0xEBF3FF);
    theme.yellow = c(0xD97706);
    theme.yellow_light = c(0xFEF3C7);

    theme.sidebar = c(0xF3F5F9);
    theme.sidebar_border = c(0xE4E9F2);
    theme.sidebar_foreground = c(0x111827);
    theme.sidebar_accent = c(0xEBF3FF);
    theme.sidebar_accent_foreground = c(0x2563EB);
    theme.sidebar_primary = c(0x2563EB);
    theme.sidebar_primary_foreground = c(0xFFFFFF);
    theme.title_bar = c(0xF3F5F9);
    theme.title_bar_border = c(0xE4E9F2);
    theme.status_bar = c(0xF3F5F9);
    theme.status_bar_border = c(0xE4E9F2);

    theme.tab_bar = c(0xFFFFFF);
    theme.tab_bar_segmented = c(0xEEF2F7);
    theme.tab = c(0xFFFFFF);
    theme.tab_active = c(0xFFFFFF);
    theme.tab_foreground = c(0x6B7280);
    theme.tab_active_foreground = c(0x111827);

    theme.table = c(0xFFFFFF);
    theme.table_head = c(0xF7F9FC);
    theme.table_head_foreground = c(0x6B7280);
    theme.table_even = c(0xFAFBFE);
    theme.table_hover = c(0xEEF2F7);
    theme.table_active = c(0xEBF3FF);
    theme.table_active_border = c(0x2563EB);
    theme.table_row_border = c(0xEEF1F6);

    theme.colors.list = c(0xFFFFFF);
    theme.list_head = c(0xF7F9FC);
    theme.list_even = c(0xFAFBFE);
    theme.list_hover = c(0xEEF2F7);
    theme.list_active = c(0xEBF3FF);
    theme.list_active_border = c(0x2563EB);

    theme.progress_bar = c(0x2563EB);
    theme.switch = c(0xCBD5E1);
    theme.switch_thumb = c(0xFFFFFF);

    theme.chart_grid = c(0xEEF1F6);
    theme.chart_1 = c(0x2563EB);
    theme.chart_2 = c(0xF59E0B);
    theme.chart_3 = c(0x8B5CF6);
    theme.chart_4 = c(0x14B8A6);
    theme.chart_5 = c(0xEC4899);

    theme.scrollbar = c(0xF3F5F9);
    theme.scrollbar_thumb = c(0xCBD5E1);
    theme.scrollbar_thumb_hover = c(0x94A3B8);
}

fn apply_dark_tokens(theme: &mut Theme) {
    theme.background = c(0x19202C);
    theme.foreground = c(0xF1F5F9);
    theme.muted = c(0x131822);
    theme.muted_foreground = c(0x8B98AE);
    theme.border = c(0x263042);
    theme.input = c(0x2E3A4F);
    theme.ring = c(0x3B82F6);
    theme.selection = c(0x1E3A5F);
    theme.caret = c(0xF1F5F9);

    theme.group_box = c(0x19202C);
    theme.group_box_foreground = c(0xF1F5F9);
    theme.popover = c(0x212A3B);
    theme.popover_foreground = c(0xF1F5F9);

    theme.primary = c(0x3B82F6);
    theme.primary_hover = c(0x60A5FA);
    theme.primary_active = c(0x2563EB);
    theme.primary_foreground = c(0xFFFFFF);

    theme.button_primary = c(0x3B82F6);
    theme.button_primary_hover = c(0x60A5FA);
    theme.button_primary_active = c(0x2563EB);
    theme.button_primary_foreground = c(0xFFFFFF);

    theme.secondary = c(0x212A3B);
    theme.secondary_hover = c(0x2B364B);
    theme.secondary_active = c(0x34415A);
    theme.secondary_foreground = c(0xF1F5F9);

    theme.button = c(0x1E2636);
    theme.button_hover = c(0x273247);
    theme.button_active = c(0x313E56);
    theme.button_foreground = c(0xF1F5F9);

    theme.button_secondary = c(0x212A3B);
    theme.button_secondary_hover = c(0x2B364B);
    theme.button_secondary_active = c(0x34415A);
    theme.button_secondary_foreground = c(0xF1F5F9);

    theme.accent = c(0x212A3B);
    theme.accent_foreground = c(0xF1F5F9);

    theme.link = c(0x60A5FA);
    theme.link_hover = c(0x93C5FD);
    theme.link_active = c(0x3B82F6);

    theme.info = c(0x3B82F6);
    theme.info_hover = c(0x60A5FA);
    theme.info_active = c(0x2563EB);
    theme.info_foreground = c(0xFFFFFF);
    theme.button_info = c(0x3B82F6);
    theme.button_info_hover = c(0x60A5FA);
    theme.button_info_active = c(0x2563EB);
    theme.button_info_foreground = c(0xFFFFFF);

    theme.success = c(0x0ECB81);
    theme.success_hover = c(0x34D399);
    theme.success_active = c(0x059669);
    theme.success_foreground = c(0x0B1512);
    theme.button_success = c(0x0ECB81);
    theme.button_success_hover = c(0x34D399);
    theme.button_success_active = c(0x059669);
    theme.button_success_foreground = c(0x0B1512);

    theme.warning = c(0xF59E0B);
    theme.warning_hover = c(0xFBBF24);
    theme.warning_active = c(0xD97706);
    theme.warning_foreground = c(0x1C1408);
    theme.button_warning = c(0xF59E0B);
    theme.button_warning_hover = c(0xFBBF24);
    theme.button_warning_active = c(0xD97706);
    theme.button_warning_foreground = c(0x1C1408);

    theme.danger = c(0xF87171);
    theme.danger_hover = c(0xFCA5A5);
    theme.danger_active = c(0xEF4444);
    theme.danger_foreground = c(0x1A0B0E);
    theme.button_danger = c(0xEF4444);
    theme.button_danger_hover = c(0xF87171);
    theme.button_danger_active = c(0xDC2626);
    theme.button_danger_foreground = c(0xFFFFFF);

    theme.red = c(0xF6465D);
    theme.red_light = c(0x361922);
    theme.green = c(0x0ECB81);
    theme.green_light = c(0x123128);
    theme.blue = c(0x3B82F6);
    theme.blue_light = c(0x1B2C4A);
    theme.yellow = c(0xF59E0B);
    theme.yellow_light = c(0x2E2411);

    theme.sidebar = c(0x0F131A);
    theme.sidebar_border = c(0x263042);
    theme.sidebar_foreground = c(0xF1F5F9);
    theme.sidebar_accent = c(0x1B2C4A);
    theme.sidebar_accent_foreground = c(0x60A5FA);
    theme.sidebar_primary = c(0x3B82F6);
    theme.sidebar_primary_foreground = c(0xFFFFFF);
    theme.title_bar = c(0x0F131A);
    theme.title_bar_border = c(0x263042);
    theme.status_bar = c(0x0F131A);
    theme.status_bar_border = c(0x263042);

    theme.tab_bar = c(0x19202C);
    theme.tab_bar_segmented = c(0x131822);
    theme.tab = c(0x19202C);
    theme.tab_active = c(0x212A3B);
    theme.tab_foreground = c(0x8B98AE);
    theme.tab_active_foreground = c(0xF1F5F9);

    theme.table = c(0x19202C);
    theme.table_head = c(0x131822);
    theme.table_head_foreground = c(0x8B98AE);
    theme.table_even = c(0x161D28);
    theme.table_hover = c(0x212A3B);
    theme.table_active = c(0x1B2C4A);
    theme.table_active_border = c(0x3B82F6);
    theme.table_row_border = c(0x1F2736);

    theme.colors.list = c(0x19202C);
    theme.list_head = c(0x131822);
    theme.list_even = c(0x161D28);
    theme.list_hover = c(0x212A3B);
    theme.list_active = c(0x1B2C4A);
    theme.list_active_border = c(0x3B82F6);

    theme.progress_bar = c(0x3B82F6);
    theme.switch = c(0x2E3A4F);
    theme.switch_thumb = c(0xF1F5F9);

    theme.chart_grid = c(0x202938);
    theme.chart_1 = c(0x3B82F6);
    theme.chart_2 = c(0xF59E0B);
    theme.chart_3 = c(0xA78BFA);
    theme.chart_4 = c(0x2DD4BF);
    theme.chart_5 = c(0xF472B6);

    theme.scrollbar = c(0x0F131A);
    theme.scrollbar_thumb = c(0x2E3A4F);
    theme.scrollbar_thumb_hover = c(0x475569);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn families(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_string()).collect()
    }

    #[test]
    fn ui_font_prefers_inter_only_when_installed() {
        let fallback = SharedString::from(".SystemUIFont");
        assert_eq!(
            select_installed_font_family(
                PREFERRED_UI_FONT_FAMILIES,
                &families(&["Segoe UI", "Inter", "Microsoft YaHei UI"]),
                &fallback,
            ),
            SharedString::from("Inter")
        );
        assert_eq!(
            select_installed_font_family(
                PREFERRED_UI_FONT_FAMILIES,
                &families(&["Segoe UI", "Microsoft YaHei UI"]),
                &fallback,
            ),
            fallback
        );
        assert_eq!(
            select_installed_font_family(PREFERRED_UI_FONT_FAMILIES, &[], &fallback),
            fallback
        );
    }

    #[test]
    fn mono_font_walks_jetbrains_then_cascadia_then_consolas_then_fallback() {
        let fallback = SharedString::from(".SystemUIFont");
        assert_eq!(
            select_installed_font_family(
                PREFERRED_MONO_FONT_FAMILIES,
                &families(&["Consolas", "Cascadia Mono", "JetBrains Mono"]),
                &fallback,
            ),
            SharedString::from("JetBrains Mono")
        );
        assert_eq!(
            select_installed_font_family(
                PREFERRED_MONO_FONT_FAMILIES,
                &families(&["Consolas", "Cascadia Mono"]),
                &fallback,
            ),
            SharedString::from("Cascadia Mono")
        );
        assert_eq!(
            select_installed_font_family(
                PREFERRED_MONO_FONT_FAMILIES,
                &families(&["Consolas", "Courier New"]),
                &fallback,
            ),
            SharedString::from("Consolas")
        );
        assert_eq!(
            select_installed_font_family(
                PREFERRED_MONO_FONT_FAMILIES,
                &families(&["Courier New"]),
                &fallback,
            ),
            fallback
        );
    }

    #[test]
    fn resolve_delta_font_families_preserves_registered_casing_and_headless_defaults() {
        let default_ui = SharedString::from(".SystemUIFont");
        let default_mono = SharedString::from(".SystemUIFont");
        assert_eq!(
            resolve_delta_font_families(&[], &default_ui, &default_mono),
            (default_ui.clone(), default_mono.clone())
        );

        let installed = families(&["inter", "Cascadia Mono", "Consolas"]);
        assert_eq!(
            resolve_delta_font_families(&installed, &default_ui, &SharedString::from("Consolas")),
            (
                SharedString::from("inter"),
                SharedString::from("Cascadia Mono")
            )
        );
    }

    #[test]
    fn theme_preference_defaults_light_toggles_and_distinguishes_palettes() {
        assert_eq!(ThemePreference::default(), ThemePreference::Light);
        assert!(!ThemePreference::Light.is_dark());
        assert!(ThemePreference::Dark.is_dark());
        assert_eq!(ThemePreference::Light.toggle(), ThemePreference::Dark);
        assert_eq!(ThemePreference::Dark.toggle(), ThemePreference::Light);
        assert_eq!(ThemePreference::parse("dark"), ThemePreference::Dark);
        assert_eq!(ThemePreference::parse("LIGHT"), ThemePreference::Light);
        assert_eq!(ThemePreference::parse("unknown"), ThemePreference::Light);

        let light = ChromePalette::for_mode(false);
        let dark = ChromePalette::for_mode(true);
        assert_ne!(light.shell, dark.shell);
        assert_ne!(light.canvas, dark.canvas);
        assert_ne!(light.surface, dark.surface);
        assert_ne!(light.shell, light.surface);
        assert_ne!(light.canvas, light.surface);
        assert_ne!(dark.shell, dark.surface);
        assert_ne!(dark.canvas, dark.surface);
    }
}
