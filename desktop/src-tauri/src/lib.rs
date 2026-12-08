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
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use text_actions_core::{actions, config, input::Input};

pub struct AppState {
    platform: Mutex<platform::Platform>,
    input: Mutex<Input>,
    error: Mutex<String>,
    transition: Mutex<Instant>,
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
fn snapshot(app: &tauri::AppHandle, screen: &str) -> Result<Snapshot> {
    let state = app.state::<AppState>();
    let config = config::load(&config::path()?)?;
    let input = state.input.lock().map_err(lock_error)?.clone();
    let error = state.error.lock().map_err(lock_error)?.clone();
    Ok(Snapshot {
        actions: actions::load()?,
        shortcut: config.shortcut().into(),
        config: config.redacted(),
        input,
        generation: state.generation.load(Ordering::SeqCst),
        error,
        wayland: platform::wayland(),
        screen: screen.into(),
    })
}
fn lock_error<T>(_: std::sync::PoisonError<T>) -> anyhow::Error {
    anyhow::anyhow!("Application state lock failed")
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
    window.set_focus()?;
    if let Err(error) = platform::overlay(source.as_ref()) {
        *state.error.lock().map_err(lock_error)? = error.to_string();
    }
    app.emit("overlay-session", snapshot(app, screen)?)?;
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
    app.global_shortcut()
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
            if !platform::wayland() {
                handle.plugin(tauri_plugin_global_shortcut::Builder::new().build())?;
                let config = config::load(&config::path()?)?;
                match register_shortcut(handle, config.shortcut()) {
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
                        show(handle, "settings")?;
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
            if std::env::args().any(|a| a == "--toggle") {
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
                    let app = app.clone();
                    let window = window.clone();
                    tauri::async_runtime::spawn(async move {
                        let at = app.state::<AppState>().transition.lock().map(|at| *at).ok();
                        if let Some(at) = at {
                            tokio::time::sleep(
                                Duration::from_millis(450).saturating_sub(at.elapsed()),
                            )
                            .await;
                            let state = app.state::<AppState>();
                            let unchanged =
                                state.transition.lock().is_ok_and(|current| *current == at);
                            if unchanged
                                && window.is_visible().unwrap_or(false)
                                && !window.is_focused().unwrap_or(true)
                            {
                                let _ = dismiss(&app);
                            }
                        }
                    });
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())?;
    Ok(())
}
