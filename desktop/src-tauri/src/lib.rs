mod commands;
mod platform;
use anyhow::{Context, Result};
use serde::Serialize;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager};
use tauri_plugin_global_shortcut::ShortcutState;
use text_actions_core::{actions, config, input::Input};

pub struct AppState {
    platform: Mutex<platform::Platform>,
    input: Mutex<Input>,
    error: Mutex<String>,
    transition: Mutex<Instant>,
    transitioning: AtomicBool,
    screen: Mutex<String>,
    generation: AtomicU64,
    capturing: AtomicBool,
    cancel: tokio::sync::watch::Sender<u64>,
    request: tokio::sync::Mutex<()>,
    settings: Mutex<()>,
    shortcut: Mutex<String>,
}
impl Default for AppState {
    fn default() -> Self {
        Self {
            platform: Mutex::default(),
            input: Mutex::new(Input::Text(String::new())),
            error: Mutex::default(),
            transition: Mutex::new(Instant::now()),
            transitioning: AtomicBool::new(false),
            screen: Mutex::new("actions".into()),
            generation: AtomicU64::new(0),
            capturing: AtomicBool::new(false),
            cancel: tokio::sync::watch::channel(0).0,
            request: tokio::sync::Mutex::new(()),
            settings: Mutex::new(()),
            shortcut: Mutex::default(),
        }
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    actions: Vec<actions::Action>,
    config: config::Config,
    input: Input,
    generation: u64,
    error: String,
    wayland: bool,
    shortcut: String,
    screen: String,
}
fn config_for_ui(state: &AppState, loaded: Result<config::Config>) -> Result<config::Config> {
    match loaded {
        Ok(config) => Ok(config),
        Err(error) => {
            *state.error.lock().map_err(lock_error)? = format!("Cannot load settings: {error}");
            *state.screen.lock().map_err(lock_error)? = "settings".into();
            Ok(config::Config::default())
        }
    }
}
fn snapshot(app: &tauri::AppHandle) -> Result<Snapshot> {
    let state = app.state::<AppState>();
    let config = config_for_ui(&state, config::path().and_then(|path| config::load(&path)))?;
    let input = state.input.lock().map_err(lock_error)?.clone();
    let error = state.error.lock().map_err(lock_error)?.clone();
    let screen = state.screen.lock().map_err(lock_error)?.clone();
    Ok(Snapshot {
        actions: actions::load()?,
        shortcut: config.shortcut().into(),
        config: config.redacted(),
        input,
        generation: state.generation.load(Ordering::SeqCst),
        error,
        wayland: platform::wayland(),
        screen,
    })
}
struct ShowTransition<'a, F: FnOnce()> {
    state: &'a AppState,
    after_show: Option<F>,
}
impl<F: FnOnce()> Drop for ShowTransition<'_, F> {
    fn drop(&mut self) {
        if let Ok(mut at) = self.state.transition.lock() {
            *at = Instant::now();
        }
        self.state.transitioning.store(false, Ordering::SeqCst);
        if let Some(after_show) = self.after_show.take() {
            after_show();
        }
    }
}
fn lock_error<T>(_: std::sync::PoisonError<T>) -> anyhow::Error {
    anyhow::anyhow!("Application state lock failed")
}
fn blur_should_dismiss(state: &AppState, at: Instant, visible: bool, focused: bool) -> bool {
    state.transition.lock().is_ok_and(|current| *current == at)
        && !state.transitioning.load(Ordering::SeqCst)
        && visible
        && !focused
}
fn schedule_blur_check(app: &tauri::AppHandle) {
    let at = app.state::<AppState>().transition.lock().map(|at| *at).ok();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(at) = at {
            tokio::time::sleep(Duration::from_millis(450).saturating_sub(at.elapsed())).await;
            if let Some(window) = app.get_webview_window("main") {
                if blur_should_dismiss(
                    &app.state::<AppState>(),
                    at,
                    window.is_visible().unwrap_or(false),
                    window.is_focused().unwrap_or(true),
                ) {
                    let _ = dismiss(&app);
                }
            }
        }
    });
}
fn dismiss(app: &tauri::AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let generation = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    state.cancel.send_replace(generation);
    *state.transition.lock().map_err(lock_error)? = Instant::now();
    *state.input.lock().map_err(lock_error)? = Input::Text(String::new());
    app.get_webview_window("main")
        .context("Overlay unavailable")?
        .hide()?;
    app.emit("overlay-hidden", ())?;
    Ok(())
}
fn show(app: &tauri::AppHandle, screen: &str) -> Result<()> {
    let window = app
        .get_webview_window("main")
        .context("Overlay unavailable")?;
    let state = app.state::<AppState>();
    state.transitioning.store(true, Ordering::SeqCst);
    let mut transition = ShowTransition {
        state: &state,
        after_show: None,
    };
    *state.screen.lock().map_err(lock_error)? = screen.into();
    *state.transition.lock().map_err(lock_error)? = Instant::now();
    let source = state.platform.lock().map_err(lock_error)?.source.clone();
    let position = source.as_ref().map(platform::source_position);
    if let Some((x, y)) = position.filter(|_| !platform::wayland()) {
        if let Some(monitor) = window.available_monitors()?.into_iter().find(|monitor| {
            let p = monitor.position();
            let s = monitor.size();
            x >= p.x && y >= p.y && x < p.x + s.width as i32 && y < p.y + s.height as i32
        }) {
            let size = monitor.size();
            let origin = monitor.position();
            let scale = monitor.scale_factor();
            let width = (640.0 * scale).min(f64::from(size.width));
            let height = (560.0 * scale).min(f64::from(size.height));
            window.set_size(tauri::PhysicalSize::new(width as u32, height as u32))?;
            window.set_position(tauri::PhysicalPosition::new(
                origin.x + (size.width as i32 - width as i32) / 2,
                origin.y + (size.height as i32 - height as i32) / 2,
            ))?;
        }
    }
    window.show()?;
    transition.after_show = Some(|| schedule_blur_check(app));
    if let Err(error) = window.set_focus() {
        *state.error.lock().map_err(lock_error)? = format!("Cannot focus overlay: {error}");
    }
    if let Err(error) = platform::overlay(source.as_ref()) {
        *state.error.lock().map_err(lock_error)? = error.to_string();
    }
    app.emit("overlay-session", snapshot(app)?)?;
    drop(transition);
    Ok(())
}
fn toggle(app: tauri::AppHandle, from_tray: bool) {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let result = (|| -> Result<()> {
            if app
                .get_webview_window("main")
                .context("Overlay unavailable")?
                .is_visible()?
            {
                return dismiss(&app);
            }
            if state.capturing.swap(true, Ordering::SeqCst) {
                return Ok(());
            }
            let captured = state
                .platform
                .lock()
                .map_err(lock_error)?
                .capture(from_tray);
            state.capturing.store(false, Ordering::SeqCst);
            state.generation.fetch_add(1, Ordering::SeqCst);
            match captured {
                Ok(input) => {
                    *state.input.lock().map_err(lock_error)? = input;
                    *state.error.lock().map_err(lock_error)? = String::new();
                }
                Err(error) => {
                    *state.input.lock().map_err(lock_error)? = Input::Text(String::new());
                    *state.error.lock().map_err(lock_error)? = error.to_string();
                }
            }
            show(&app, "actions")
        })();
        if let Err(error) = result {
            let _ = app.emit("overlay-error", error.to_string());
        }
    });
}
fn register_shortcut(app: &tauri::AppHandle, shortcut: &str) -> Result<()> {
    let parsed: tauri_plugin_global_shortcut::Shortcut = shortcut.parse()?;
    anyhow::ensure!(
        !parsed.mods.is_empty(),
        "Shortcut needs at least one modifier"
    );
    app.try_state::<tauri_plugin_global_shortcut::GlobalShortcut<tauri::Wry>>()
        .context("Global shortcut service unavailable")?
        .on_shortcut(shortcut, |app, _, event| {
            if event.state == ShortcutState::Pressed {
                toggle(app.clone(), false);
            }
        })?;
    Ok(())
}
fn same_shortcut(old: &str, new: &str) -> bool {
    use tauri_plugin_global_shortcut::Shortcut;
    match (old.parse::<Shortcut>(), new.parse::<Shortcut>()) {
        (Ok(old), Ok(new)) => old == new,
        _ => false,
    }
}
pub fn run() {
    if let Err(error) = cli() {
        eprintln!("Text Actions: {error}");
        std::process::exit(1);
    }
}
fn cli() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args
        .first()
        .is_some_and(|s| matches!(s.as_str(), "export" | "import"))
    {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::System::Console::AttachConsole(
                windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
            );
        }
        let path = config::path()?;
        let file = args
            .iter()
            .skip(1)
            .find(|a| a.as_str() != "--include-keys")
            .map(std::path::PathBuf::from)
            .unwrap_or(text_actions_core::transfer::default_path()?);
        if args[0] == "export" {
            text_actions_core::transfer::export(
                &config::load(&path)?,
                &file,
                args.iter().any(|a| a == "--include-keys"),
            )?;
            println!("Exported settings to {}", file.display());
        } else {
            let imported = text_actions_core::transfer::import(&path, &file)?;
            println!(
                "Imported {} models; previous settings saved as config.json.bak",
                imported.models.len()
            );
        }
        return Ok(());
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if args.iter().any(|a| a == "--toggle") {
                toggle(app.clone(), false);
            }
        }))
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::run_action,
            commands::hide,
            commands::output,
            commands::get_model,
            commands::save_model,
            commands::delete_model,
            commands::set_model,
            commands::set_fallback,
            commands::save_profile,
            commands::save_shortcut,
            commands::export_settings,
            commands::import_settings
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let handle = app.handle();
            if platform::wayland() {
                // A fixed-size window maps floating in Hyprland. Switching a tiled
                // window to floating later hands focus to the window under the
                // pointer (float_switch_override_focus), which dismisses the overlay.
                if let Some(window) = handle.get_webview_window("main") {
                    window.set_resizable(false)?;
                }
            }
            let state = handle.state::<AppState>();
            let config =
                config_for_ui(&state, config::path().and_then(|path| config::load(&path)))?;
            if !platform::wayland() {
                let registration = handle
                    .plugin(tauri_plugin_global_shortcut::Builder::new().build())
                    .map_err(anyhow::Error::from)
                    .and_then(|()| register_shortcut(handle, config.shortcut()));
                match registration {
                    Ok(()) => {
                        *handle
                            .state::<AppState>()
                            .shortcut
                            .lock()
                            .map_err(lock_error)? = config.shortcut().into()
                    }
                    Err(error) => {
                        *handle
                            .state::<AppState>()
                            .error
                            .lock()
                            .map_err(lock_error)? = format!("Global shortcut unavailable: {error}");
                        *state.screen.lock().map_err(lock_error)? = "settings".into();
                    }
                }
            }
            use tauri::menu::{Menu, MenuItem};
            let open = MenuItem::with_id(app, "open", "Open", true, None::<&str>)?;
            let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &settings, &quit])?;
            tauri::tray::TrayIconBuilder::new()
                .icon(tauri::image::Image::from_bytes(include_bytes!(
                    "../icons/icon.png"
                ))?)
                .menu(&menu)
                .tooltip("Text Actions")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => toggle(app.clone(), true),
                    "settings" => {
                        if let Err(error) = show(app, "settings") {
                            let _ = app.emit("overlay-error", error.to_string());
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            let startup_settings = state.screen.lock().map_err(lock_error)?.as_str() == "settings";
            if startup_settings {
                if let Err(error) = show(handle, "settings") {
                    *state.error.lock().map_err(lock_error)? = error.to_string();
                }
            } else if std::env::args().any(|a| a == "--toggle") {
                toggle(handle.clone(), false);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            match event {
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let _ = dismiss(app);
                }
                tauri::WindowEvent::Focused(false) => {
                    if app.state::<AppState>().transitioning.load(Ordering::SeqCst) {
                        return;
                    }
                    schedule_blur_check(app);
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completed_show_checks_unfocused_windows_and_ignores_stale_checks() {
        let state = AppState::default();
        state.transitioning.store(true, Ordering::SeqCst);
        drop(ShowTransition {
            state: &state,
            after_show: Some(|| {}),
        });
        let at = *state.transition.lock().unwrap();
        assert!(blur_should_dismiss(&state, at, true, false));
        assert!(!blur_should_dismiss(&state, at, true, true));
        assert!(!blur_should_dismiss(&state, at, false, false));
        *state.transition.lock().unwrap() = at + Duration::from_millis(1);
        assert!(!blur_should_dismiss(&state, at, true, false));
    }
    #[test]
    fn shown_transition_schedules_check_on_error_but_unshown_does_not() {
        let state = AppState::default();
        let checks = std::cell::Cell::new(0);
        for shown in [false, true] {
            state.transitioning.store(true, Ordering::SeqCst);
            let result = (|| -> Result<()> {
                let mut guard = ShowTransition {
                    state: &state,
                    after_show: None,
                };
                if shown {
                    guard.after_show = Some(|| checks.set(checks.get() + 1));
                }
                anyhow::bail!("snapshot or emit failed")
            })();
            assert!(result.is_err());
            assert_eq!(checks.get(), usize::from(shown));
            assert!(!state.transitioning.load(Ordering::SeqCst));
        }
    }
    #[test]
    fn malformed_settings_are_reported_on_settings_screen() {
        let state = AppState::default();
        let result = config_for_ui(&state, config::parse("{broken"));
        assert!(result.unwrap().models.is_empty());
        assert_eq!(*state.screen.lock().unwrap(), "settings");
        assert!(state
            .error
            .lock()
            .unwrap()
            .starts_with("Cannot load settings:"));
    }
    #[test]
    fn controlled_show_ends_with_a_fresh_blur_grace_period() {
        let state = AppState::default();
        *state.transition.lock().unwrap() = Instant::now() - Duration::from_secs(2);
        state.transitioning.store(true, Ordering::SeqCst);
        {
            let _guard = ShowTransition {
                state: &state,
                after_show: Some(|| {}),
            };
            assert!(state.transitioning.load(Ordering::SeqCst));
        }
        assert!(!state.transitioning.load(Ordering::SeqCst));
        assert!(state.transition.lock().unwrap().elapsed() < Duration::from_millis(450));
    }
    #[test]
    fn application_state_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<AppState>();
    }
}
