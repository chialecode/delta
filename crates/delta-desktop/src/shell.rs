//! Clean pure-Rust DELTA desktop shell on `nsh` + `nsh-longbridge` (`D-43`).
//!
//! Preserves all OS shell contracts (`--restore-args`, `--build-info`, `--version`, `--help`,
//! `--data-dir`, `--background`, `--ui-smoke`, `--verification-resident`, single-instance mutex,
//! named-pipe IPC, Win32 system tray, `settings/layout.json`, and in-app updater) while rendering
//! a clean, serene empty workspace page ready for step-by-step feature building.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use delta_app::{
    apply_process_quiet_guards, count_visible_windows_for_current_process,
    ensure_writable_data_dir, resolve_app_paths, run_quiet_command, sanitize_terminal_output,
    BuildChannel, ControlCommand, ControlReply, ControlServer, ControlStatus, ErrorEnvelope,
    InstallIdentity, InstanceLock, QuietJobObject, ResolvedAppPaths, SingleInstance,
};
use nsh_core::{
    desktop::{QuitMode, WindowAttributes, WindowKind},
    element::desktop::{
        current_window, on_app_quit, on_reopen, quit as quit_app, set_quit_mode,
        window as app_window, WindowRef,
    },
    geometry::{px, size},
    prelude::*,
};
use nsh_longbridge::{
    empty, empty_header, empty_title, provide_theme_scope,
    theme::{semantic, ScopeTokens},
};
use serde_json::{json, Value};

use crate::lifecycle::{
    emit_event, update_state, ExitPhase, ExitReason, LifecycleOptions, PendingExit, UpdateStatus,
    APPLY_CONFIRMED_BUSY, APPLY_REQUESTED, IGNORE_CONTROL,
};
use crate::lock_or_recover;
use crate::settings::{
    layout_config_path, load_or_default_layout, save_layout_config, save_shell_state,
    write_settings_atomic, ShellLayoutConfig, ShellStateSnapshot,
};
use crate::settings_window::settings_window_root;
use crate::state::WorkspaceState;
use crate::titlebar::immersive_title_bar_options;
use crate::tray::{
    decide_startup_mode, decide_window_close, BackgroundStartupMode, CloseDecision, TrayCommand,
};
use crate::workspace::workspace_root;

#[derive(Debug, Clone)]
struct ShellRuntimeConfig {
    display_name: String,
    data_dir: Option<PathBuf>,
    startup_mode: BackgroundStartupMode,
    start_visible: bool,
    enable_lifecycle_tick: bool,
}

impl Default for ShellRuntimeConfig {
    fn default() -> Self {
        Self {
            display_name: "DELTA".to_string(),
            data_dir: None,
            startup_mode: BackgroundStartupMode::NormalWindow,
            start_visible: true,
            enable_lifecycle_tick: false,
        }
    }
}

static SHELL_CONFIG: Mutex<Option<ShellRuntimeConfig>> = Mutex::new(None);
static ACTIVE_CONTROL_SERVER: Mutex<Option<ControlServer>> = Mutex::new(None);
static ACTIVE_INSTANCE_LOCK: Mutex<Option<InstanceLock>> = Mutex::new(None);
static SHELL_MOUNTED_PING: AtomicBool = AtomicBool::new(false);

const SOURCE_BUILD_APP_ID: &str = "ChialeCode.DELTA.Source";

fn active_shell_config() -> ShellRuntimeConfig {
    lock_or_recover(&SHELL_CONFIG).clone().unwrap_or_default()
}

fn set_shell_config(config: ShellRuntimeConfig) {
    *lock_or_recover(&SHELL_CONFIG) = Some(config);
}

fn acquire_data_dir_lock(data_dir: &Path) -> Result<InstanceLock, ErrorEnvelope> {
    ensure_writable_data_dir(data_dir)
        .map_err(|err| ErrorEnvelope::new("DATA_DIR_NOT_WRITABLE", err.to_string(), false))?;
    InstanceLock::acquire(data_dir)
        .map_err(|err| ErrorEnvelope::new("DATA_DIR_LOCK_FAILED", err.to_string(), false))
}

/// Persist `settings/layout.json` on exit without clobbering valid external edits made on disk
/// while the shell was running (`D-37`).
fn persist_layout_on_exit(
    data_dir: &Path,
    cached: &ShellLayoutConfig,
) -> Result<ShellLayoutConfig, ErrorEnvelope> {
    let target = if layout_config_path(data_dir).exists() {
        let (fresh, _fallback) = load_or_default_layout(data_dir);
        fresh
    } else {
        cached.clone()
    };
    save_layout_config(data_dir, &target)?;
    Ok(target)
}

fn cleanup_runtime_on_exit() {
    crate::tray::dispose_active_tray();
    crate::lifecycle::clear_control_receiver();
    // Dropping `ControlServer` stops the pipe listener after flushing any in-flight reply.
    let _ = lock_or_recover(&ACTIVE_CONTROL_SERVER).take();
    // Release `delta.lock` explicitly before `quit_app()` / `run_app()`'s `std::process::exit()`.
    let _ = lock_or_recover(&ACTIVE_INSTANCE_LOCK).take();
}

/// Build the serene, visually unified empty shell page on `nsh-longbridge` theme tokens (`D-43`).
fn empty_shell_content() -> impl IntoElement {
    let title = active_shell_config().display_name;
    let t = provide_theme_scope(ScopeTokens::new());
    view()
        .test_id("delta-empty-shell")
        .flex_1()
        .w_full()
        .h_full()
        .bg(move || t.color(semantic::BACKGROUND))
        .text_color(move || t.color(semantic::FOREGROUND))
        .items_center()
        .justify_center()
        .child(empty().child(empty_header().child(empty_title().child(title))))
}

/// Standalone component wrapping the clean empty shell surface for headless verification (`D-43`).
#[component]
pub fn EmptyShellPage() -> impl IntoElement {
    empty_shell_content()
}

/// Hidden verification root mounted inside `AppView` for `--ui-smoke` and
/// `--verification-resident` (`D-25` quietness: never opens a visible window, while still
/// verifying full `empty_shell_content()` mount and `HostChannel::send` -> `on_host_event`).
#[cfg(windows)]
#[component]
fn HiddenVerificationShell() -> impl IntoElement {
    set_quit_mode(QuitMode::Explicit);
    on_host_event("delta.verify.ping", |_| {
        SHELL_MOUNTED_PING.store(true, Ordering::SeqCst);
    });
    empty_shell_content()
}

/// Root desktop shell component wired to NSH's window lifecycle, tray commands, and control pipe.
#[component]
pub fn ShellApp() -> impl IntoElement {
    let cfg = active_shell_config();
    set_quit_mode(QuitMode::Explicit);

    let visible = signal(cfg.start_visible);
    let main_win = stored(None::<WindowRef>);
    let focus_on_open = stored(false);
    let pending_exit = stored(None::<PendingExit>);
    let quit_requested_once = stored(false);
    let minimized_once = stored(false);
    let layout_state = stored(
        cfg.data_dir
            .as_deref()
            .map(|dir| load_or_default_layout(dir).0)
            .unwrap_or_default(),
    );
    let workspace_state = WorkspaceState::new(
        cfg.display_name.clone(),
        cfg.data_dir.clone(),
        layout_state.get(),
    );
    provide_context(workspace_state);
    workspace_state.install_workspace_download_poller();

    let reveal_window: Rc<dyn Fn()> = Rc::new(move || {
        crate::tray::set_hidden_in_tray(false);
        let was_visible = visible.get_untracked();
        if !was_visible {
            // Defer `focus()` until `.content()` runs so NSH activates the exact `AppWindow`
            // right after its first paint without ever touching the hidden host `AppView`.
            focus_on_open.replace(true);
            visible.set(true);
        } else if let Some(win) = main_win.with(|w| w.clone()) {
            win.focus();
        }
    });

    {
        let reveal = Rc::clone(&reveal_window);
        on_reopen(move || reveal());
    }

    {
        let reveal = Rc::clone(&reveal_window);
        effect(move || {
            if workspace_state.main_focus_nonce.get() > 0 {
                untracked(|| reveal());
            }
        });
    }

    on_app_quit(|| async {
        cleanup_runtime_on_exit();
    });

    if cfg.enable_lifecycle_tick {
        let data_dir = cfg.data_dir.clone();
        let tick: Rc<dyn Fn()> = Rc::new({
            let reveal = Rc::clone(&reveal_window);
            move || {
                // 1. Drain tray commands (`ShowWindow` / `QuitApp`).
                while let Some(cmd) = crate::tray::next_tray_command() {
                    match cmd {
                        TrayCommand::ShowWindow => reveal(),
                        TrayCommand::QuitApp => {
                            if pending_exit.with(|p| p.is_none()) {
                                pending_exit.replace(Some(PendingExit::new(ExitReason::UserQuit)));
                            }
                        }
                    }
                }

                // 2. Drain user quit requests from close handler.
                if crate::tray::take_user_quit_requested() && pending_exit.with(|p| p.is_none()) {
                    pending_exit.replace(Some(PendingExit::new(ExitReason::UserQuit)));
                }

                // 3. Drain control-pipe requests (`focus` / `quit-for-update`).
                while let Some((command, reply_tx)) = crate::lifecycle::next_control_request() {
                    match command {
                        ControlCommand::Focus => {
                            emit_event("control-focus", json!({}));
                            if crate::lifecycle::options().is_some_and(|o| o.allow_focus) {
                                reveal();
                            }
                            let _ = reply_tx.send(ControlReply::new(ControlStatus::Ok, "focused"));
                        }
                        ControlCommand::QuitForUpdate => {
                            emit_event("control-quit-for-update", json!({}));
                            if pending_exit.with(|p| p.is_some()) {
                                let _ = reply_tx.send(ControlReply::new(
                                    ControlStatus::Busy,
                                    "exit already in progress",
                                ));
                            } else {
                                pending_exit
                                    .replace(Some(PendingExit::new(ExitReason::Control(reply_tx))));
                            }
                        }
                    }
                }

                // 4. Handle explicit in-app update apply trigger.
                if APPLY_REQUESTED.swap(false, Ordering::SeqCst)
                    && pending_exit.with(|p| p.is_none())
                {
                    pending_exit.replace(Some(PendingExit::new(ExitReason::ApplyUpdate)));
                }

                // 5. Advance save-then-exit state machine.
                advance_pending_exit(
                    data_dir.as_deref(),
                    &pending_exit,
                    &layout_state,
                    visible.get_untracked(),
                );
            }
        });

        let wake_tick = Rc::clone(&tick);
        on_host_event("delta.wake", move |_| wake_tick());

        let interval_tick = Rc::clone(&tick);
        let _timer = set_interval(Duration::from_millis(100), move || interval_tick());
    }

    let minimize_on_start = cfg.startup_mode == BackgroundStartupMode::MinimizedTaskbar;
    let mut attrs = WindowAttributes::default();
    attrs.close_on_press = Some(false);
    attrs.title_bar = Some(immersive_title_bar_options());
    attrs.min_size = Some(Some(size(px(960.0), px(600.0))));
    if minimize_on_start {
        attrs.activate = Some(false);
    }

    let data_dir_for_close = cfg.data_dir.clone();
    let main_window_el = app_window()
        .id("main")
        .title(cfg.display_name.clone())
        .default_size(size(px(1280.0), px(800.0)))
        .restore_bounds(!minimize_on_start)
        .open(visible)
        .attributes(attrs)
        .on_close_press(move |_| {
            // Reload close_action from disk in case settings changed outside the shell.
            let close_action = if let Some(dir) = data_dir_for_close.as_deref() {
                let (fresh, _) = load_or_default_layout(dir);
                layout_state.replace(fresh);
                layout_state.with(|l| l.close_action)
            } else {
                workspace_state.close_action.get_untracked()
            };
            match decide_window_close(
                close_action,
                crate::tray::is_active(),
                crate::tray::is_force_exiting(),
            ) {
                CloseDecision::AllowImmediateClose => {
                    cleanup_runtime_on_exit();
                    quit_app();
                }
                CloseDecision::HideToTray => {
                    workspace_state.close_settings_window();
                    crate::tray::set_hidden_in_tray(true);
                    visible.set(false);
                }
                CloseDecision::GracefulQuit => {
                    if quit_requested_once.replace(true) {
                        crate::tray::mark_force_exit();
                        cleanup_runtime_on_exit();
                        quit_app();
                    } else if pending_exit.with(|p| p.is_none()) {
                        pending_exit.replace(Some(PendingExit::new(ExitReason::UserQuit)));
                    }
                }
            }
        })
        .content(move || {
            let current = current_window();
            if focus_on_open.replace(false) {
                current.focus();
            }
            // `WindowMode` only defines `Normal`/`Maximized`/`FullScreen`; minimize once after
            // `first_show` reports the window visible so `SW_SHOWNOACTIVATE` cannot undo it.
            if minimize_on_start {
                let win_for_min = current.clone();
                effect(move || {
                    if let Some(st) = win_for_min.state() {
                        if st.visible && !st.minimized && !minimized_once.replace(true) {
                            win_for_min.minimize();
                        }
                    }
                });
            }
            main_win.replace(Some(current));
            cleanup(move || {
                main_win.replace(None);
            });
            workspace_root()
        });

    let mut settings_attrs = WindowAttributes::default();
    settings_attrs.title_bar = Some(immersive_title_bar_options());
    settings_attrs.resizable = Some(true);
    settings_attrs.min_size = Some(Some(size(px(640.0), px(420.0))));
    settings_attrs.close_on_escape = Some(true);

    let settings_win = app_window()
        .id("settings")
        .kind(WindowKind::Normal)
        .title(format!("{} - 设置", cfg.display_name))
        .default_size(size(px(760.0), px(540.0)))
        .open(workspace_state.settings_window_open)
        .on_open_change(move |e| workspace_state.settings_window_open.set(e.open))
        .attributes(settings_attrs)
        .content(move || {
            let win = current_window();
            let initial_nonce = workspace_state.settings_focus_nonce.get_untracked();
            effect(move || {
                if workspace_state.settings_focus_nonce.get() > initial_nonce {
                    win.focus();
                }
            });
            settings_window_root()
        });

    view().child(main_window_el).child(settings_win)
}

fn advance_pending_exit(
    data_dir: Option<&Path>,
    pending_exit: &Stored<Option<PendingExit>>,
    layout_state: &Stored<ShellLayoutConfig>,
    window_visible: bool,
) {
    let Some(mut exit) = pending_exit.with(Option::take) else {
        return;
    };
    if exit.timed_out() {
        match exit.reason {
            ExitReason::Control(reply_tx) => {
                let _ = reply_tx.send(ControlReply::new(
                    ControlStatus::Busy,
                    "timed out waiting to save settings",
                ));
            }
            ExitReason::ApplyUpdate => {
                crate::lifecycle::set_update_failed(
                    "UPDATE_TIMEOUT",
                    "timed out while preparing update",
                );
            }
            ExitReason::UserQuit => {
                crate::tray::mark_force_exit();
                cleanup_runtime_on_exit();
                quit_app();
            }
        }
        return;
    }

    match exit.phase {
        ExitPhase::CheckBusy => {
            exit.phase = ExitPhase::SaveSettings;
            pending_exit.replace(Some(exit));
            advance_pending_exit(data_dir, pending_exit, layout_state, window_visible);
        }
        ExitPhase::SaveSettings => {
            if let Some(dir) = data_dir {
                let cfg = layout_state.get();
                match persist_layout_on_exit(dir, &cfg) {
                    Ok(saved) => {
                        layout_state.replace(saved);
                    }
                    Err(err) => match exit.reason {
                        ExitReason::Control(reply_tx) => {
                            let _ = reply_tx
                                .send(ControlReply::new(ControlStatus::SaveFailed, err.message));
                            return;
                        }
                        ExitReason::ApplyUpdate => {
                            crate::lifecycle::set_update_failed(&err.code, &err.message);
                            return;
                        }
                        ExitReason::UserQuit => {}
                    },
                }
            }
            exit.phase = ExitPhase::Finish;
            pending_exit.replace(Some(exit));
            advance_pending_exit(data_dir, pending_exit, layout_state, window_visible);
        }
        ExitPhase::Finish => {
            let window_was_open = window_visible && !crate::tray::is_hidden_in_tray();
            match exit.reason {
                ExitReason::Control(reply_tx) => {
                    let relaunch_args = crate::lifecycle::options()
                        .map(|o| {
                            crate::tray::relaunch_args_for_update(
                                &o.relaunch_args,
                                window_was_open,
                                !o.allow_focus,
                            )
                        })
                        .unwrap_or_default();
                    let mut reply = ControlReply::new(ControlStatus::Ok, "ready for update");
                    reply.relaunch_args = relaunch_args;
                    let _ = reply_tx.send(reply);
                    emit_event("exit-for-update", json!({}));
                    crate::tray::mark_force_exit();
                    cleanup_runtime_on_exit();
                    quit_app();
                }
                ExitReason::ApplyUpdate => {
                    let Some(dir) = data_dir else {
                        crate::lifecycle::set_update_failed(
                            "UPDATE_NO_DATA_DIR",
                            "data directory missing",
                        );
                        return;
                    };
                    let version = update_state()
                        .and_then(|s| s.offer.map(|o| o.manifest.version))
                        .unwrap_or_default();
                    crate::lifecycle::set_update_status(UpdateStatus::Applying { version });
                    match crate::lifecycle::backup_and_launch_installer(dir, window_was_open) {
                        Ok(()) => {
                            crate::tray::mark_force_exit();
                            cleanup_runtime_on_exit();
                            quit_app();
                        }
                        Err(err) => {
                            crate::lifecycle::set_update_failed(err.code(), &err.to_string());
                        }
                    }
                }
                ExitReason::UserQuit => {
                    crate::tray::mark_force_exit();
                    cleanup_runtime_on_exit();
                    quit_app();
                }
            }
        }
    }
}

/// Owned temporary directory cleaned up when verification finishes.
struct VerificationDirectory {
    path: PathBuf,
}

impl VerificationDirectory {
    fn create(base: &Path, tag: &str) -> Result<Self, ErrorEnvelope> {
        fs::create_dir_all(base)
            .map_err(|e| ErrorEnvelope::new("TEMP_DIR_CREATE", e.to_string(), false))?;
        let path = base.join(format!("delta_m3_{tag}_{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&path)
            .map_err(|e| ErrorEnvelope::new("TEMP_DIR_CREATE", e.to_string(), false))?;
        Ok(Self { path })
    }

    fn cleanup(&self) -> Result<(), ErrorEnvelope> {
        if self.path.exists() {
            fs::remove_dir_all(&self.path)
                .map_err(|e| ErrorEnvelope::new("TEMP_DIR_CLEANUP", e.to_string(), false))?;
        }
        Ok(())
    }
}

fn quiet_window_check() -> Result<(), ErrorEnvelope> {
    if count_visible_windows_for_current_process() > 0 {
        return Err(ErrorEnvelope::new(
            "VISIBLE_VERIFICATION_WINDOW",
            "verification unexpectedly created a visible window",
            false,
        ));
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId,
        };
        let fg = GetForegroundWindow();
        if !fg.is_null() {
            let mut pid = 0;
            GetWindowThreadProcessId(fg, &mut pid);
            if pid == std::process::id() {
                return Err(ErrorEnvelope::new(
                    "VERIFICATION_FOCUS_STOLEN",
                    "verification window unexpectedly acquired foreground focus",
                    false,
                ));
            }
        }
    }
    Ok(())
}

/// Pump any pending Win32 messages on the current thread without blocking.
#[cfg(windows)]
fn pump_pending_win32_messages() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(windows)]
fn run_ui_smoke(data_dir: &Path, entry_started: Instant) -> Result<Value, ErrorEnvelope> {
    use nsh_platform_windows::windows::Win32::{
        System::Ole::{OleInitialize, OleUninitialize},
        UI::WindowsAndMessaging::DestroyWindow,
    };
    use nsh_platform_windows::{App, AppOptions, AppView, Root};

    // Exercise atomic settings persistence roundtrip under the temp verification directory.
    let (default_cfg, fallback) = load_or_default_layout(data_dir);
    if fallback.is_some() {
        return Err(ErrorEnvelope::new(
            "SMOKE_SETTINGS",
            "unexpected layout fallback on fresh data dir",
            false,
        ));
    }
    save_layout_config(data_dir, &default_cfg)?;

    let identity = InstallIdentity::current();
    let display_name = identity
        .map(InstallIdentity::display_name)
        .unwrap_or("DELTA Dev")
        .to_string();
    let app_id = identity
        .map(InstallIdentity::app_user_model_id)
        .unwrap_or(SOURCE_BUILD_APP_ID)
        .to_string();

    set_shell_config(ShellRuntimeConfig {
        display_name: display_name.clone(),
        data_dir: Some(data_dir.to_path_buf()),
        startup_mode: BackgroundStartupMode::TrayOnly,
        start_visible: false,
        enable_lifecycle_tick: false,
    });

    SHELL_MOUNTED_PING.store(false, Ordering::SeqCst);
    let host_channel = nsh_engine::HostChannel::new();
    let ping_channel = host_channel.clone();

    unsafe {
        let _ = OleInitialize(None);
    }

    let smoke_result = (|| -> Result<Value, ErrorEnvelope> {
        let view = AppView::new(
            None,
            AppOptions {
                title: display_name,
                app_id,
                size: (1280, 800),
                skip_taskbar: true,
                single_instance: false,
                background: true,
                data_dir: Some(data_dir.to_path_buf()),
                host: host_channel,
                ..Default::default()
            },
        )
        .map_err(|e| ErrorEnvelope::new("NATIVE_WINDOW_FAILED", e.to_string(), false))?;

        let hwnd = view.hwnd();
        let native_window_created = !hwnd.0.is_null();
        if !native_window_created {
            view.stop();
            return Err(ErrorEnvelope::new(
                "NATIVE_WINDOW_NOT_FOUND",
                "NSH hidden AppView returned null HWND",
                false,
            ));
        }

        view.load(App::Rust(Root::of::<HiddenVerificationShell>()));
        let _ = ping_channel.send("delta.verify.ping", json!({"ok": true}));

        let poll_res = (|| -> Result<Option<u64>, ErrorEnvelope> {
            let deadline = Instant::now() + Duration::from_secs(20);
            while Instant::now() < deadline {
                pump_pending_win32_messages();
                quiet_window_check()?;
                if SHELL_MOUNTED_PING.load(Ordering::SeqCst) {
                    return Ok(Some(entry_started.elapsed().as_millis() as u64));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None)
        })();

        let quiet_res = quiet_window_check();
        view.stop();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        drop(view);

        let first_screen_ms = poll_res?;
        quiet_res?;

        let first_screen_ms = first_screen_ms.ok_or_else(|| {
            ErrorEnvelope::new(
                "SMOKE_TIMEOUT",
                "NSH hidden shell did not report mount within 20 s",
                false,
            )
        })?;

        Ok(json!({
            "status": "passed",
            "mode": "nsh-hidden-window-smoke",
            "native_window_created": true,
            "visible_windows": count_visible_windows_for_current_process(),
            "focus_stolen": false,
            "first_screen_ms": first_screen_ms,
        }))
    })();

    unsafe {
        OleUninitialize();
    }

    smoke_result
}

#[cfg(not(windows))]
fn run_ui_smoke(_data_dir: &Path, _entry_started: Instant) -> Result<Value, ErrorEnvelope> {
    Err(ErrorEnvelope::new(
        "WINDOWS_REQUIRED",
        "--ui-smoke requires Windows",
        false,
    ))
}

struct ResidentOptions {
    seed: bool,
    pending_state: Option<String>,
    busy_ms: Option<u64>,
    apply_update: bool,
    ignore_control: bool,
    max_seconds: u64,
}

#[cfg(windows)]
fn run_verification_resident(
    paths: ResolvedAppPaths,
    options: ResidentOptions,
) -> Result<(), ErrorEnvelope> {
    use nsh_platform_windows::windows::Win32::{
        System::Ole::{OleInitialize, OleUninitialize},
        UI::WindowsAndMessaging::DestroyWindow,
    };
    use nsh_platform_windows::{App, AppOptions, AppView, Root};

    let data_dir = paths.data_dir.clone();
    fs::create_dir_all(&data_dir)
        .map_err(|e| ErrorEnvelope::new("RESIDENT_DATA_DIR", e.to_string(), false))?;

    let (layout_cfg, _) = load_or_default_layout(&data_dir);
    save_layout_config(&data_dir, &layout_cfg)?;

    if options.seed {
        let seed_path = data_dir.join("settings").join("seed.json");
        if !seed_path.exists() {
            let seed_bytes = serde_json::to_vec_pretty(&json!({
                "schema_version": 1,
                "seed_id": "m3-shell-seed",
                "note": "Upgrade must keep this shell setting."
            }))
            .map_err(|e| ErrorEnvelope::new("RESIDENT_SEED", e.to_string(), false))?;
            write_settings_atomic(&seed_path, "seed", &seed_bytes, "RESIDENT_SEED")?;
        }
    }

    IGNORE_CONTROL.store(options.ignore_control, Ordering::SeqCst);
    APPLY_REQUESTED.store(false, Ordering::SeqCst);
    APPLY_CONFIRMED_BUSY.store(false, Ordering::SeqCst);
    crate::lifecycle::initialize_updates(data_dir.clone(), options.apply_update);

    let identity = InstallIdentity::current();
    let display_name = identity
        .map(InstallIdentity::display_name)
        .unwrap_or("DELTA Test")
        .to_string();
    let app_id = identity
        .map(InstallIdentity::app_user_model_id)
        .unwrap_or("ChialeCode.DELTA.Test")
        .to_string();

    set_shell_config(ShellRuntimeConfig {
        display_name: display_name.clone(),
        data_dir: Some(data_dir.clone()),
        startup_mode: BackgroundStartupMode::TrayOnly,
        start_visible: false,
        enable_lifecycle_tick: false,
    });

    SHELL_MOUNTED_PING.store(false, Ordering::SeqCst);
    let host_channel = nsh_engine::HostChannel::new();
    let ping_channel = host_channel.clone();

    unsafe {
        let _ = OleInitialize(None);
    }

    let result = (|| -> Result<(), ErrorEnvelope> {
        let view = AppView::new(
            None,
            AppOptions {
                title: display_name,
                app_id,
                size: (1280, 800),
                skip_taskbar: true,
                single_instance: false,
                background: true,
                data_dir: Some(data_dir.clone()),
                host: host_channel,
                ..Default::default()
            },
        )
        .map_err(|e| ErrorEnvelope::new("NATIVE_WINDOW_FAILED", e.to_string(), false))?;
        let hwnd = view.hwnd();
        view.load(App::Rust(Root::of::<HiddenVerificationShell>()));
        let _ = ping_channel.send("delta.verify.ping", json!({"ok": true}));

        let started = Instant::now();
        let deadline = started + Duration::from_secs(options.max_seconds);
        let mut ready_emitted = false;
        let mut busy_until: Option<Instant> = None;
        let mut pending_dirty = options.pending_state.clone();
        let mut apply_sent = false;
        let mut busy_prompted = false;

        let loop_res = (|| -> Result<(), ErrorEnvelope> {
            loop {
                pump_pending_win32_messages();
                quiet_window_check()?;

                if Instant::now() >= deadline {
                    emit_event("resident-timeout", json!({}));
                    break;
                }

                if !ready_emitted {
                    if SHELL_MOUNTED_PING.load(Ordering::SeqCst) {
                        ready_emitted = true;
                        if let Some(ms) = options.busy_ms {
                            busy_until = Some(Instant::now() + Duration::from_millis(ms));
                        }
                        emit_event(
                            "resident-ready",
                            json!({
                                "process_id": std::process::id(),
                                "build_info": delta_app::build_info("delta-desktop"),
                                "pending_state": pending_dirty.is_some(),
                                "busy_ms": options.busy_ms,
                            }),
                        );
                    } else {
                        std::thread::sleep(Duration::from_millis(20));
                        continue;
                    }
                }

                let is_busy = busy_until.is_some_and(|until| Instant::now() < until);

                // Drain control pipe requests.
                if let Some((command, reply_tx)) = crate::lifecycle::next_control_request() {
                    match command {
                        ControlCommand::Focus => {
                            emit_event("control-focus", json!({}));
                            let _ = reply_tx.send(ControlReply::new(ControlStatus::Ok, "focused"));
                        }
                        ControlCommand::QuitForUpdate => {
                            emit_event("control-quit-for-update", json!({}));
                            if is_busy {
                                emit_event(
                                    "exit-refused",
                                    json!({"reason": "background work in progress"}),
                                );
                                let _ = reply_tx.send(ControlReply::new(
                                    ControlStatus::Busy,
                                    "background work in progress",
                                ));
                            } else {
                                if let Some(text) = pending_dirty.take() {
                                    if let Err(err) =
                                        save_shell_state(&data_dir, &ShellStateSnapshot::new(text))
                                    {
                                        let _ = reply_tx.send(ControlReply::new(
                                            ControlStatus::SaveFailed,
                                            err.message,
                                        ));
                                        continue;
                                    }
                                    emit_event("exit-state-saved", json!({}));
                                }
                                if let Err(err) = persist_layout_on_exit(&data_dir, &layout_cfg) {
                                    let _ = reply_tx.send(ControlReply::new(
                                        ControlStatus::SaveFailed,
                                        err.message,
                                    ));
                                    continue;
                                }
                                let relaunch_args = crate::lifecycle::options()
                                    .map(|o| {
                                        crate::tray::relaunch_args_for_update(
                                            &o.relaunch_args,
                                            false,
                                            !o.allow_focus,
                                        )
                                    })
                                    .unwrap_or_default();
                                let mut reply =
                                    ControlReply::new(ControlStatus::Ok, "ready for update");
                                reply.relaunch_args = relaunch_args;
                                let _ = reply_tx.send(reply);
                                emit_event("exit-for-update", json!({}));
                                break;
                            }
                        }
                    }
                }

                // Drive online update verification flow (`M3-A-08`).
                if options.apply_update {
                    match update_state().map(|s| s.status) {
                        Some(UpdateStatus::Ready { version }) if !apply_sent => {
                            if is_busy {
                                if !busy_prompted {
                                    busy_prompted = true;
                                    crate::lifecycle::set_update_status(
                                        UpdateStatus::BusyConfirm {
                                            version: version.clone(),
                                            detail: "后台任务进行中".into(),
                                        },
                                    );
                                    emit_event("update-busy-prompt", json!({"version": version}));
                                }
                            } else {
                                apply_sent = true;
                                if let Some(text) = pending_dirty.take() {
                                    save_shell_state(&data_dir, &ShellStateSnapshot::new(text))?;
                                    emit_event("exit-state-saved", json!({}));
                                }
                                persist_layout_on_exit(&data_dir, &layout_cfg)?;
                                crate::lifecycle::set_update_status(UpdateStatus::Applying {
                                    version,
                                });
                                crate::lifecycle::backup_and_launch_installer(&data_dir, false)
                                    .map_err(|e| {
                                        crate::lifecycle::set_update_failed(
                                            e.code(),
                                            &e.to_string(),
                                        );
                                        ErrorEnvelope::new(e.code(), e.to_string(), false)
                                    })?;
                                emit_event("exit-for-update", json!({}));
                                break;
                            }
                        }
                        Some(UpdateStatus::BusyConfirm { version, .. }) if !is_busy => {
                            emit_event("update-retry-when-idle", json!({}));
                            crate::lifecycle::set_update_status(UpdateStatus::Ready { version });
                        }
                        Some(UpdateStatus::Failed { code, message }) => {
                            return Err(ErrorEnvelope::new(code, message, false));
                        }
                        _ => {}
                    }
                }

                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(())
        })();

        view.stop();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        drop(view);
        loop_res
    })();

    unsafe {
        OleUninitialize();
    }

    result
}

#[cfg(not(windows))]
fn run_verification_resident(
    _paths: ResolvedAppPaths,
    _options: ResidentOptions,
) -> Result<(), ErrorEnvelope> {
    Err(ErrorEnvelope::new(
        "WINDOWS_REQUIRED",
        "--verification-resident requires Windows",
        false,
    ))
}

/// Main entrypoint invoked by `crates/delta-desktop/src/main.rs`.
pub fn run_desktop_entrypoint() -> ExitCode {
    let entry_started = Instant::now();
    apply_process_quiet_guards();
    let _job = QuietJobObject::new().inspect(|j| {
        let _ = j.assign_current_process();
    });

    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // The installer restarts the app with its previous arguments, hex-encoded (`S-31`).
    if let Some(position) = args.iter().position(|a| a == "--restore-args") {
        match args
            .get(position + 1)
            .and_then(|encoded| delta_app::update::decode_relaunch_args(encoded))
        {
            Some(restored) if !restored.iter().any(|a| a == "--restore-args") => args = restored,
            _ => {
                eprintln!("invalid --restore-args");
                return ExitCode::from(2);
            }
        }
    }
    let has_flag = |f: &str| args.iter().any(|a| a == f);
    let parse_flag = |f: &str| args.windows(2).find(|w| w[0] == f).map(|w| w[1].clone());

    if has_flag("--build-info") {
        println!("{}", delta_app::build_info("delta-desktop"));
        return ExitCode::SUCCESS;
    }

    if has_flag("--version") || has_flag("-V") {
        println!(
            "{} {} ({})",
            InstallIdentity::current()
                .map(InstallIdentity::name)
                .unwrap_or("delta-source"),
            delta_app::app_version(),
            BuildChannel::current().as_str()
        );
        return ExitCode::SUCCESS;
    }

    if has_flag("--help") || has_flag("-h") {
        println!(
            "delta - Pure-Rust NSH desktop shell\n\
             Flags:\n\
             - --data-dir <dir>\n\
             - --background (start in the system tray without showing a window; install-dev uses it)\n\
             - --ui-smoke [--data-dir <dir>]\n\
             - --build-info | --version | --help"
        );
        return ExitCode::SUCCESS;
    }

    let cli_data_dir = parse_flag("--data-dir").map(PathBuf::from);
    if has_flag("--ui-smoke") {
        let _ = delta_app::opt_out_of_execution_speed_throttling();
        let base = cli_data_dir.unwrap_or_else(std::env::temp_dir);
        let owned = match VerificationDirectory::create(&base, "smoke") {
            Ok(owned) => owned,
            Err(error) => {
                eprintln!("{}", sanitize_terminal_output(&error.message));
                return ExitCode::from(1);
            }
        };
        let smoke = run_ui_smoke(&owned.path, entry_started);
        let cleanup = owned.cleanup();
        let final_res = match (smoke, cleanup) {
            (Err(err), _) => Err(err),
            (Ok(_), Err(cleanup_err)) => Err(cleanup_err),
            (Ok(v), Ok(())) => Ok(v),
        };
        return match final_res {
            Ok(mut v) => {
                v["build_info"] = delta_app::build_info("delta-desktop");
                println!("{}", sanitize_terminal_output(&v.to_string()));
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}", sanitize_terminal_output(&e.message));
                ExitCode::from(1)
            }
        };
    }

    // Gate-only hidden resident mode: never available to the user's release/dev identities.
    let resident = has_flag("--verification-resident");
    let identity = InstallIdentity::current();
    if resident && identity.is_some_and(|identity| !identity.is_test()) {
        eprintln!("verification mode is restricted to test identities");
        return ExitCode::from(2);
    }

    // Single instance (`S-29`): a second start only signals the running instance.
    let _instance = match identity.map(SingleInstance::acquire) {
        None => None,
        Some(Ok(instance)) => Some(instance),
        Some(Err(delta_app::InstanceError::AlreadyRunning(_))) => {
            let identity = identity.unwrap();
            // D-36 `--background` must stay silent and never pop/focus an existing window.
            if has_flag("--background") {
                println!(
                    "{}",
                    json!({"status": "already-running-background", "identity": identity.name()})
                );
                return ExitCode::SUCCESS;
            }
            let reply = delta_app::send_control_command(
                identity,
                ControlCommand::Focus,
                Duration::from_secs(10),
            );
            println!(
                "{}",
                json!({
                    "status": "signalled-existing-instance",
                    "identity": identity.name(),
                    "reply": reply.as_ref().ok(),
                    "error": reply.as_ref().err().map(|e| e.code())
                })
            );
            return ExitCode::SUCCESS;
        }
        Some(Err(error)) => {
            eprintln!("{}", sanitize_terminal_output(&error.to_string()));
            return ExitCode::from(1);
        }
    };

    #[cfg(windows)]
    if let Some(identity) = identity {
        let aumid: Vec<u16> = identity
            .app_user_model_id()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(aumid.as_ptr());
        }
    }

    let paths = match resolve_app_paths(None, cli_data_dir.as_deref()) {
        Ok(paths) => paths,
        Err(error) => {
            eprintln!("{}", sanitize_terminal_output(&error.to_string()));
            return ExitCode::from(1);
        }
    };

    // Fail fast on non-writable data roots and protect the data directory with `delta.lock` (`D-26`).
    let instance_lock = match acquire_data_dir_lock(&paths.data_dir) {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!("{}", sanitize_terminal_output(&error.message));
            return ExitCode::from(1);
        }
    };
    *lock_or_recover(&ACTIVE_INSTANCE_LOCK) = Some(instance_lock);

    let mut relaunch_args = Vec::new();
    if let Some(dir) = &cli_data_dir {
        relaunch_args.extend(["--data-dir".to_string(), dir.display().to_string()]);
    }
    if resident {
        relaunch_args.push("--verification-resident".into());
        if let Some(seconds) = parse_flag("--verification-max-seconds") {
            relaunch_args.extend(["--verification-max-seconds".into(), seconds]);
        }
    }
    crate::lifecycle::install_options(LifecycleOptions {
        relaunch_args,
        allow_focus: !resident,
        backup_root: paths.default_backup_dir.clone(),
        emit_events: resident,
        event_log: resident.then(|| paths.data_dir.join("verification-events.jsonl")),
    });

    let host_channel = nsh_engine::HostChannel::new();
    let (control_sender, control_receiver) = std::sync::mpsc::channel();
    crate::lifecycle::install_control_receiver(control_receiver);
    let control_wake = (!resident).then(|| host_channel.clone());
    let control_server = identity.and_then(|identity| {
        ControlServer::start(
            identity,
            crate::lifecycle::bridge_handler(control_sender, control_wake.clone()),
        )
        .map_err(|error| eprintln!("{}", sanitize_terminal_output(&error.to_string())))
        .ok()
    });
    *lock_or_recover(&ACTIVE_CONTROL_SERVER) = control_server;

    if resident {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            emit_event("resident-panic", json!({"message": info.to_string()}));
            previous(info);
        }));
        emit_event("resident-started", json!({"args": args.clone()}));
        let options = ResidentOptions {
            seed: has_flag("--verification-seed"),
            pending_state: parse_flag("--verification-pending-state")
                .or_else(|| parse_flag("--verification-pending-note")),
            busy_ms: parse_flag("--verification-busy-ms")
                .or_else(|| parse_flag("--verification-busy-sync-ms"))
                .and_then(|v| v.parse().ok()),
            apply_update: has_flag("--verification-apply-update"),
            ignore_control: has_flag("--verification-ignore-control"),
            max_seconds: parse_flag("--verification-max-seconds")
                .and_then(|v| v.parse().ok())
                .unwrap_or(240),
        };
        let code = match run_verification_resident(paths, options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                emit_event(
                    "resident-failed",
                    json!({"code": error.code, "message": error.message}),
                );
                ExitCode::from(1)
            }
        };
        cleanup_runtime_on_exit();
        return code;
    }

    // Interactive desktop launch on pure-Rust NSH (`D-43`).
    let data_dir = paths.data_dir.clone();
    let background = has_flag("--background");
    let display_name = identity
        .map(InstallIdentity::display_name)
        .unwrap_or("DELTA Dev")
        .to_string();
    let app_id = identity
        .map(InstallIdentity::app_user_model_id)
        .unwrap_or(SOURCE_BUILD_APP_ID)
        .to_string();

    crate::lifecycle::initialize_updates(data_dir.clone(), false);
    let _tray_guard =
        crate::tray::start_interactive_tray(&display_name, Some(host_channel.clone()));
    let startup_mode = decide_startup_mode(background, crate::tray::is_active());
    let start_visible = startup_mode != BackgroundStartupMode::TrayOnly;
    crate::tray::set_hidden_in_tray(!start_visible);

    set_shell_config(ShellRuntimeConfig {
        display_name: display_name.clone(),
        data_dir: Some(data_dir.clone()),
        startup_mode,
        start_visible,
        enable_lifecycle_tick: true,
    });

    #[cfg(windows)]
    {
        use nsh_platform_windows::{run_app, AppOptions, AppSource, Root};

        let code = run_app(
            AppSource::Rust(Root::of::<ShellApp>()),
            AppOptions {
                title: display_name,
                app_id,
                size: (1280, 800),
                // Keep NSH's built-in single_instance disabled so DELTA's preserved
                // `delta_app::SingleInstance` named-pipe IPC remains the sole owner.
                single_instance: false,
                background: false,
                data_dir: Some(data_dir),
                host: host_channel,
                ..Default::default()
            },
        );
        cleanup_runtime_on_exit();
        code
    }
    #[cfg(not(windows))]
    {
        let _ = (app_id, host_channel, _tray_guard);
        cleanup_runtime_on_exit();
        eprintln!("DELTA desktop currently targets Windows");
        ExitCode::from(1)
    }
}

/// Verify via `cargo metadata` that `delta-desktop` depends on `delta-app` and does not directly
/// depend on forbidden legacy or backend-only crates.
pub fn verify_desktop_dependency_boundary() -> Result<Vec<String>, ErrorEnvelope> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .unwrap_or(&manifest_dir);
    let res = run_quiet_command(
        OsStr::new("cargo"),
        ["metadata", "--locked", "--format-version", "1"],
        Some(root),
        &BTreeMap::new(),
    )
    .map_err(|e| ErrorEnvelope::new("METADATA_FAILED", e, false))?;
    if res.status_code != Some(0) {
        return Err(ErrorEnvelope::new("METADATA_FAILED", res.stderr, false));
    }
    let v: Value = serde_json::from_str(&res.stdout)
        .map_err(|e| ErrorEnvelope::new("METADATA_PARSE", e.to_string(), false))?;
    let pkg = v["packages"]
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|p| p["name"].as_str() == Some("delta-desktop"))
        })
        .ok_or_else(|| ErrorEnvelope::new("METADATA_PKG", "delta-desktop not found", false))?;
    let mut deps: Vec<String> = pkg["dependencies"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|d| d["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    deps.sort();
    deps.dedup();
    for forbidden in [
        "delta-data",
        "delta-core",
        "delta-model",
        "gpui-kit",
        "rusqlite",
        "tokio",
        "reqwest",
    ] {
        if deps.iter().any(|d| d == forbidden) {
            return Err(ErrorEnvelope::new(
                "BOUNDARY_VIOLATION",
                format!("delta-desktop directly depends on forbidden crate '{forbidden}'"),
                false,
            ));
        }
    }
    Ok(deps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};
    use nsh_testing::Headless;

    use crate::settings::{ActivePage, ThemeMode};
    use crate::tray::CloseAction;

    static SHELL_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn desktop_engine_config(root: Root) -> EngineConfig {
        let mut config = EngineConfig::new(root);
        config.environment.os = nsh_core::platform::Os::Windows;
        config.environment.idiom = nsh_core::platform::Idiom::Desktop;
        config
    }

    #[test]
    fn empty_shell_app_mounts_cleanly_headless_with_zero_visible_windows() {
        let _guard = lock_or_recover(&SHELL_TEST_LOCK);
        apply_process_quiet_guards();
        set_shell_config(ShellRuntimeConfig::default());

        let mut app = Headless::start(desktop_engine_config(Root::of::<ShellApp>()))
            .expect("headless NSH engine starts");
        app.wait_for("id:delta-workspace-root")
            .expect("workspace root container mounts");
        app.wait_for("id:main-titlebar")
            .expect("main immersive titlebar mounts");
        app.wait_for("id:nav-page-chart")
            .expect("left rail Chart nav mounts");
        app.wait_for("id:nav-page-data")
            .expect("left rail Data nav mounts");
        app.wait_for("id:right-icon-rail")
            .expect("far-right icon rail mounts");
        assert_eq!(app.window_ids(), Ok(vec!["main".to_string()]));
        assert_eq!(app.screen().count("id:delta-workspace-root"), Ok(1));
        assert_eq!(
            count_visible_windows_for_current_process(),
            0,
            "D-25 violation: headless test must create 0 visible OS windows"
        );
    }

    #[test]
    fn shell_app_standalone_settings_window_is_non_modal_and_live_synced() {
        let _guard = lock_or_recover(&SHELL_TEST_LOCK);
        apply_process_quiet_guards();

        let base = std::env::var_os("DELTA_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let owned = VerificationDirectory::create(&base, "multiwin_settings").unwrap();
        set_shell_config(ShellRuntimeConfig {
            display_name: "DELTA".to_string(),
            data_dir: Some(owned.path.clone()),
            startup_mode: BackgroundStartupMode::NormalWindow,
            start_visible: true,
            enable_lifecycle_tick: false,
        });

        let mut app = Headless::start(desktop_engine_config(Root::of::<ShellApp>()))
            .expect("headless NSH multi-window shell starts");
        app.set_viewport(size(px(1280.0), px(800.0)))
            .expect("set main window viewport");
        app.wait_for("id:delta-workspace-root")
            .expect("workspace root mounts");
        app.wait_for("id:main-titlebar")
            .expect("main immersive titlebar mounts");
        assert_eq!(app.window_ids(), Ok(vec!["main".to_string()]));

        // 1. Open standalone Settings window from Main left icon rail.
        app.press("id:left-rail-settings-btn")
            .expect("open standalone Settings window");
        app.wait_for("id:delta-settings-window")
            .expect("standalone Settings window mounts");
        app.wait_for("id:settings-titlebar")
            .expect("settings immersive titlebar mounts");
        app.wait_for("id:settings-category-sidebar")
            .expect("settings category sidebar mounts");
        assert_eq!(
            app.window_ids(),
            Ok(vec!["main".to_string(), "settings".to_string()])
        );

        // 2. Switch categories inside Settings window and modify preferences.
        app.press("id:settings-cat-window")
            .expect("switch to WindowBehavior category");
        app.wait_for("id:settings-panel-window")
            .expect("WindowBehavior panel visible");
        app.press("id:settings-win-close-quit")
            .expect("toggle close action to Quit");

        app.press("id:settings-cat-chart")
            .expect("switch to ChartDefaults category");
        app.wait_for("id:settings-panel-chart")
            .expect("ChartDefaults panel visible");
        app.press("id:settings-win-chart-grid")
            .expect("toggle show_grid off");

        app.press("id:settings-cat-appearance")
            .expect("switch to Appearance category");
        app.wait_for("id:settings-panel-appearance")
            .expect("Appearance panel visible");
        app.press("id:settings-win-theme-dark")
            .expect("switch theme to Dark");

        // 3. While Settings is STILL OPEN, freely interact with Main (non-modal verification).
        app.press("id:nav-page-data")
            .expect("navigate Main to Data page while Settings is open");
        app.wait_for("id:delta-data-page")
            .expect("Main switches to Data page cleanly");
        app.press("id:right-rail-data-activity")
            .expect("open Main DataActivity right sidebar while Settings is open");
        app.wait_for("id:data-right-activity")
            .expect("Main right sidebar opens cleanly");
        assert_eq!(
            app.window_ids(),
            Ok(vec!["main".to_string(), "settings".to_string()]),
            "Settings window must remain open while interacting with Main"
        );

        // 4. Switch Main back to Chart, then click Settings again to refocus Settings without
        //    spawning a duplicate window.
        app.press("id:nav-page-chart")
            .expect("switch Main back to Chart page");
        app.wait_for("id:delta-chart-page")
            .expect("Main returns to Chart page");
        app.press("id:left-rail-settings-btn")
            .expect("click Settings button while Settings is already open");
        assert_eq!(
            app.window_ids().expect("query window ids").len(),
            2,
            "refocusing Settings must not spawn duplicate windows"
        );
        assert!(
            app.window_state("settings")
                .expect("query settings window state")
                .expect("settings window exists")
                .focused,
            "refocusing Settings must bring Settings window to foreground"
        );
        assert!(
            !app.window_state("main")
                .expect("query main window state")
                .expect("main window exists")
                .focused,
            "Main must not hold foreground focus while Settings is focused"
        );

        // 5. Clicking "前往数据页面" inside Settings navigates Main to Data page AND brings
        //    Main window to the foreground while keeping Settings open.
        app.press("id:settings-cat-about")
            .expect("switch to DataAndAbout category");
        app.wait_for("id:settings-panel-about")
            .expect("DataAndAbout panel visible");
        app.press("id:settings-win-goto-data")
            .expect("click goto-data button inside standalone Settings");
        app.wait_for("id:delta-data-page")
            .expect("Main navigates to Data page from Settings CTA");
        assert!(
            app.window_state("main")
                .expect("query main window state after goto-data")
                .expect("main window exists")
                .focused,
            "clicking settings-win-goto-data must bring Main window to foreground"
        );
        assert!(
            !app.window_state("settings")
                .expect("query settings window state after goto-data")
                .expect("settings window exists")
                .focused,
            "Settings window must yield focus to Main after goto-data"
        );
        assert_eq!(
            app.window_ids(),
            Ok(vec!["main".to_string(), "settings".to_string()]),
            "Settings window remains open (non-modal) after focusing Main"
        );

        // 6. Close Settings window via native close button; Main remains open & healthy.
        app.press_window_close("settings")
            .expect("close standalone Settings window");
        app.wait_for_gone("id:delta-settings-window", Duration::from_secs(2))
            .expect("Settings window unmounts on close");
        assert_eq!(app.window_ids(), Ok(vec!["main".to_string()]));
        assert_eq!(app.screen().count("id:delta-workspace-root"), Ok(1));
        assert_eq!(app.screen().count("id:delta-data-page"), Ok(1));

        // 7. Reopen Settings via left rail, refocus Main via goto-data, then refocus reopened
        //    Settings cleanly without creating duplicates.
        app.press("id:left-rail-settings-btn")
            .expect("reopen standalone Settings window after close");
        app.wait_for("id:delta-settings-window")
            .expect("standalone Settings window remounts");
        assert_eq!(
            app.window_ids(),
            Ok(vec!["main".to_string(), "settings".to_string()])
        );
        assert!(
            app.window_state("settings")
                .expect("query reopened settings state")
                .expect("settings window exists")
                .focused,
            "reopened Settings window must acquire focus"
        );
        app.press("id:settings-win-goto-data")
            .expect("refocus Main from reopened Settings");
        assert!(
            app.window_state("main")
                .expect("query main window state after second goto-data")
                .expect("main window exists")
                .focused,
            "goto-data from reopened Settings must focus Main"
        );
        app.press("id:left-rail-settings-btn")
            .expect("refocus reopened Settings window");
        assert_eq!(
            app.window_ids()
                .expect("query window ids after refocus")
                .len(),
            2,
            "refocusing reopened Settings must not spawn duplicate windows"
        );
        assert!(
            app.window_state("settings")
                .expect("query refocused settings state")
                .expect("settings window exists")
                .focused,
            "refocusing reopened Settings must bring Settings back to foreground"
        );

        // 8. Close reopened Settings cleanly.
        app.press_window_close("settings")
            .expect("close reopened standalone Settings window");
        app.wait_for_gone("id:delta-settings-window", Duration::from_secs(2))
            .expect("reopened Settings window unmounts on close");
        assert_eq!(app.window_ids(), Ok(vec!["main".to_string()]));

        // Verify persisted preferences from both windows.
        let (reloaded, fallback) = load_or_default_layout(&owned.path);
        assert!(fallback.is_none());
        assert_eq!(reloaded.close_action, CloseAction::Quit);
        assert_eq!(reloaded.theme_mode, ThemeMode::Dark);
        assert!(!reloaded.chart_display.show_grid);
        assert_eq!(reloaded.active_page, ActivePage::Data);

        assert_eq!(
            count_visible_windows_for_current_process(),
            0,
            "D-25 violation: multi-window headless test must create 0 visible OS windows"
        );
        owned.cleanup().unwrap();
    }

    #[test]
    fn shell_app_hide_main_to_tray_closes_standalone_settings_window() {
        let _guard = lock_or_recover(&SHELL_TEST_LOCK);
        let _tray_guard = crate::tray::activate_for_test();
        apply_process_quiet_guards();

        let base = std::env::var_os("DELTA_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let owned = VerificationDirectory::create(&base, "hide_tray_settings").unwrap();
        set_shell_config(ShellRuntimeConfig {
            display_name: "DELTA".to_string(),
            data_dir: Some(owned.path.clone()),
            startup_mode: BackgroundStartupMode::NormalWindow,
            start_visible: true,
            enable_lifecycle_tick: false,
        });

        let mut app = Headless::start(desktop_engine_config(Root::of::<ShellApp>()))
            .expect("headless NSH multi-window shell starts");
        app.wait_for("id:delta-workspace-root")
            .expect("workspace root mounts");

        app.press("id:left-rail-settings-btn")
            .expect("open standalone Settings window");
        app.wait_for("id:delta-settings-window")
            .expect("standalone Settings window mounts");
        assert_eq!(
            app.window_ids(),
            Ok(vec!["main".to_string(), "settings".to_string()])
        );

        // Default CloseAction is MinimizeToTray; closing Main hides it to tray AND closes Settings.
        app.press_window_close("main")
            .expect("close Main window to tray");
        app.wait_for_gone("id:delta-settings-window", Duration::from_secs(2))
            .expect("Settings window closes when Main hides to tray");
        app.wait_for_gone("id:delta-workspace-root", Duration::from_secs(2))
            .expect("Main window hides to tray");
        assert_eq!(app.window_ids(), Ok(Vec::<String>::new()));
        assert!(
            crate::tray::is_hidden_in_tray(),
            "Main window close with MinimizeToTray must mark hidden_in_tray"
        );
        assert_eq!(
            count_visible_windows_for_current_process(),
            0,
            "D-25 violation: tray-hide headless test must create 0 visible OS windows"
        );
        owned.cleanup().unwrap();
    }

    #[test]
    fn empty_shell_page_component_mounts_cleanly_headless() {
        let _guard = lock_or_recover(&SHELL_TEST_LOCK);
        apply_process_quiet_guards();
        set_shell_config(ShellRuntimeConfig::default());

        let mut app = Headless::start(EngineConfig::new(Root::of::<EmptyShellPage>()))
            .expect("headless NSH engine starts");
        app.wait_for("id:delta-empty-shell")
            .expect("empty shell page mounts");
        assert!(app.screen().shows("DELTA"));
        assert_eq!(count_visible_windows_for_current_process(), 0);
    }

    #[test]
    fn desktop_dependency_boundary_uses_nsh_and_excludes_forbidden_crates() {
        apply_process_quiet_guards();
        let deps = verify_desktop_dependency_boundary().unwrap();
        assert!(deps.contains(&"delta-app".to_string()));
        assert!(deps.contains(&"nsh-core".to_string()));
        assert!(deps.contains(&"nsh-longbridge".to_string()));
        assert!(!deps.contains(&"gpui-kit".to_string()));
    }

    #[test]
    fn data_dir_lock_rejects_non_writable_path_and_concurrent_second_holder() {
        apply_process_quiet_guards();
        let base = std::env::var_os("DELTA_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let owned = VerificationDirectory::create(&base, "lock").unwrap();

        // A regular file as data_dir must fail fast without fallback.
        let file_path = owned.path.join("not-a-dir");
        fs::write(&file_path, b"occupied").unwrap();
        let err = acquire_data_dir_lock(&file_path).err().unwrap();
        assert_eq!(err.code, "DATA_DIR_NOT_WRITABLE");

        // Exclusive lock blocks concurrent acquisition and releases cleanly on drop.
        let data_dir = owned.path.join("profile");
        let first = acquire_data_dir_lock(&data_dir).unwrap();
        assert!(data_dir.join("delta.lock").exists());
        let second_err = acquire_data_dir_lock(&data_dir).err().unwrap();
        assert_eq!(second_err.code, "DATA_DIR_LOCK_FAILED");
        drop(first);
        let reacquired = acquire_data_dir_lock(&data_dir).unwrap();
        drop(reacquired);

        owned.cleanup().unwrap();
    }

    #[test]
    fn persist_layout_on_exit_preserves_external_disk_edits() {
        apply_process_quiet_guards();
        let base = std::env::var_os("DELTA_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let owned = VerificationDirectory::create(&base, "exit_layout").unwrap();

        // Simulate startup cache having MinimizeToTray while user edited layout.json on disk.
        let cached = ShellLayoutConfig::default();
        assert_eq!(
            cached.close_action,
            crate::tray::CloseAction::MinimizeToTray
        );
        let layout_path = layout_config_path(&owned.path);
        fs::create_dir_all(layout_path.parent().unwrap()).unwrap();
        fs::write(
            &layout_path,
            br#"{"version":1,"close_action":"quit","custom_pref":"keep-me"}"#,
        )
        .unwrap();

        let saved = persist_layout_on_exit(&owned.path, &cached).unwrap();
        assert_eq!(saved.close_action, crate::tray::CloseAction::Quit);
        let on_disk: Value = serde_json::from_slice(&fs::read(&layout_path).unwrap()).unwrap();
        assert_eq!(on_disk["close_action"], "quit");
        assert_eq!(on_disk["custom_pref"], "keep-me");

        owned.cleanup().unwrap();
    }
}
