//! DELTA pure-Rust desktop shell built on Longbridge Native Shell (`nsh` + `nsh-longbridge`, `D-43`).

pub mod chart_page;
pub mod data_page;
pub mod icons;
pub mod lifecycle;
pub mod settings;
pub mod settings_window;
pub mod shell;
pub mod state;
pub mod titlebar;
pub mod tray;
pub mod workspace;

pub(crate) fn lock_or_recover<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub use settings::{
    layout_config_path, load_or_default_layout, load_shell_state, normalize_hex_color,
    parse_hex_color_rgb, save_layout_config, save_shell_state, shell_state_path,
    update_layout_config, ActivePage, BollConfig, CandleColorScheme, ChartDisplayPrefs,
    ChartIndicatorsConfig, EmaConfig, IndicatorLineStyle, MaConfig, MaLineConfig, MacdConfig,
    RightSidebarTool, RsiConfig, ShellLayoutConfig, ShellStateSnapshot, SubIndicator, ThemeMode,
    DEFAULT_INDICATOR_WIDTH_TENTHS, INDICATOR_COLOR_PALETTE, INDICATOR_WIDTH_CHOICES_TENTHS,
    LAYOUT_SCHEMA_VERSION,
};
pub use settings_window::SettingsWindowRoot;
pub use shell::{
    run_desktop_entrypoint, verify_desktop_dependency_boundary, EmptyShellPage, ShellApp,
};
pub use state::SettingsCategory;
pub use titlebar::TITLEBAR_HEIGHT;
pub use tray::{
    decide_startup_mode, decide_window_close, relaunch_args_for_update, BackgroundStartupMode,
    CloseAction, CloseDecision,
};
