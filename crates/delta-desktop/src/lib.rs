//! DELTA pure-Rust desktop shell built on Longbridge Native Shell (`nsh` + `nsh-longbridge`, `D-43`).

pub mod lifecycle;
pub mod settings;
pub mod shell;
pub mod tray;

pub(crate) fn lock_or_recover<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub use settings::{
    layout_config_path, load_or_default_layout, load_shell_state, save_layout_config,
    save_shell_state, shell_state_path, ShellLayoutConfig, ShellStateSnapshot,
    LAYOUT_SCHEMA_VERSION,
};
pub use shell::{
    run_desktop_entrypoint, verify_desktop_dependency_boundary, EmptyShellPage, ShellApp,
};
pub use tray::{
    decide_startup_mode, decide_window_close, relaunch_args_for_update, BackgroundStartupMode,
    CloseAction, CloseDecision,
};
