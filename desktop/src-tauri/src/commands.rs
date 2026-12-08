use super::{
    dismiss, lock_error, platform, register_shortcut, same_shortcut, show, snapshot, AppState,
    Snapshot,
};
use anyhow::{Context, Result};
use std::sync::atomic::Ordering;
use tauri::{Manager, State};
use text_actions_core::{
    actions,
    config::{self, Config, Model},
    prompt::Request,
    provider::{Completion, Provider},
    transfer,
};
fn ipc<T>(result: Result<T>) -> Result<T, String> {
    result.map_err(|e| e.to_string())
}
#[tauri::command]
pub fn bootstrap(app: tauri::AppHandle) -> Result<Snapshot, String> {
    ipc(snapshot(&app, "actions"))
}
#[tauri::command]
pub fn hide(app: tauri::AppHandle) -> Result<(), String> {
    ipc(dismiss(&app))
}
#[tauri::command]
pub async fn run_action(
    app: tauri::AppHandle,
    request: Request,
    generation: u64,
) -> Result<Completion, String> {
    let state = app.state::<AppState>();
    let _guard = state
        .request
        .try_lock()
        .map_err(|_| "A request is already running")?;
    let mut cancellation = state.cancel.subscribe();
    if generation != state.generation.load(Ordering::SeqCst) {
        return Err("Session dismissed".into());
    }
    let config = ipc(config::path().and_then(|path| config::load(&path)))?;
    let actions = ipc(actions::load())?;
    let provider = ipc(Provider::new())?;
    tokio::select! {
        result = provider.run(&config, &actions, &request) => {
            if generation != state.generation.load(Ordering::SeqCst) { return Err("Session dismissed".into()); }
            ipc(result)
        },
        _ = cancellation.changed() => Err("Request cancelled".into()),
    }
}
#[tauri::command]
pub async fn output(
    app: tauri::AppHandle,
    text: String,
    replace: bool,
    generation: u64,
) -> Result<(), String> {
    if generation != app.state::<AppState>().generation.load(Ordering::SeqCst) {
        return Err("Session dismissed".into());
    }
    if text.is_empty() || text.len() > text_actions_core::provider::MAX_RESULT_BYTES {
        return Err("Invalid result length".into());
    }
    ipc(dismiss(&app))?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let result = state
            .platform
            .lock()
            .map_err(lock_error)
            .and_then(|mut platform| platform.output(&text, replace));
        if let Err(error) = &result {
            if let Ok(mut message) = state.error.lock() {
                *message = error.to_string();
            }
            let _ = show(&app, "actions");
        }
        ipc(result)
    })
    .await
    .map_err(|e| e.to_string())?
}
fn mutate(state: &AppState, change: impl FnOnce(&mut Config) -> Result<()>) -> Result<Config> {
    let _guard = state.settings.lock().map_err(lock_error)?;
    let path = config::path()?;
    let mut config = config::load(&path)?;
    change(&mut config)?;
    config::save(&path, &config)?;
    Ok(config.redacted())
}
#[tauri::command]
pub fn get_model(state: State<AppState>, id: String) -> Result<Model, String> {
    ipc((|| {
        let _guard = state.settings.lock().map_err(lock_error)?;
        Ok(config::load(&config::path()?)?.select(&id)?.clone())
    })())
}
#[tauri::command]
pub fn save_model(state: State<AppState>, model: Model) -> Result<Config, String> {
    ipc(mutate(&state, |config| config.save_model(model)))
}
#[tauri::command]
pub fn delete_model(state: State<AppState>, id: String) -> Result<Config, String> {
    ipc(mutate(&state, |config| {
        config.delete_model(&id);
        Ok(())
    }))
}
#[tauri::command]
pub fn set_model(state: State<AppState>, id: String) -> Result<Config, String> {
    ipc(mutate(&state, |config| {
        config.select(&id)?;
        config.default_model = id;
        Ok(())
    }))
}
#[tauri::command]
pub fn set_fallback(state: State<AppState>, id: String) -> Result<Config, String> {
    ipc(mutate(&state, |config| {
        if !id.is_empty() {
            config.select(&id)?;
        }
        config.fallback_model = id;
        Ok(())
    }))
}
#[tauri::command]
pub fn save_profile(state: State<AppState>, profile: String) -> Result<Config, String> {
    ipc(mutate(&state, |config| {
        anyhow::ensure!(profile.len() <= 200_000, "Profile too large");
        config.profile = profile;
        Ok(())
    }))
}
#[tauri::command]
pub fn save_shortcut(app: tauri::AppHandle, shortcut: String) -> Result<Config, String> {
    ipc((|| {
        anyhow::ensure!(
            !platform::wayland(),
            "Set the shortcut in your desktop settings on Wayland"
        );
        let state = app.state::<AppState>();
        let _guard = state.settings.lock().map_err(lock_error)?;
        let path = config::path()?;
        let mut config = config::load(&path)?;
        let new = if shortcut.is_empty() {
            config::default_shortcut(std::env::consts::OS)
        } else {
            &shortcut
        };
        let mut old = state.shortcut.lock().map_err(lock_error)?;
        let changed = !same_shortcut(&old, new);
        if changed {
            register_shortcut(&app, new)?;
            if !old.is_empty() {
                use tauri_plugin_global_shortcut::GlobalShortcutExt;
                if let Err(error) = app.global_shortcut().unregister(old.as_str()) {
                    app.global_shortcut().unregister(new)?;
                    return Err(error.into());
                }
            }
        }
        config.shortcut = shortcut.clone();
        if let Err(error) = config::save(&path, &config) {
            if changed {
                use tauri_plugin_global_shortcut::GlobalShortcutExt;
                app.global_shortcut().unregister(new)?;
                if !old.is_empty() {
                    register_shortcut(&app, &old)?;
                }
            }
            return Err(error);
        }
        *old = config.shortcut().into();
        Ok(config.redacted())
    })())
}
#[tauri::command]
pub fn export_settings(state: State<AppState>, file: String) -> Result<String, String> {
    ipc((|| {
        let _guard = state.settings.lock().map_err(lock_error)?;
        let file = if file.is_empty() {
            transfer::default_path()?
        } else {
            file.into()
        };
        transfer::export(&config::load(&config::path()?)?, &file, false)?;
        Ok(format!(
            "Exported to {} (literal API keys omitted)",
            file.display()
        ))
    })())
}
#[tauri::command]
pub fn import_settings(app: tauri::AppHandle, file: String) -> Result<Config, String> {
    ipc((|| {
        let state = app.state::<AppState>();
        let _guard = state.settings.lock().map_err(lock_error)?;
        let path = config::path()?;
        let file = if file.is_empty() {
            transfer::default_path()?
        } else {
            file.into()
        };
        let local = config::load(&path)?;
        let incoming = transfer::replacement(&std::fs::read_to_string(&file)?, &local)?;
        let mut old = state.shortcut.lock().map_err(lock_error)?;
        let changed = !platform::wayland() && !same_shortcut(&old, incoming.shortcut());
        if changed {
            register_shortcut(&app, incoming.shortcut())?;
            if !old.is_empty() {
                use tauri_plugin_global_shortcut::GlobalShortcutExt;
                if let Err(error) = app.global_shortcut().unregister(old.as_str()) {
                    app.global_shortcut().unregister(incoming.shortcut())?;
                    return Err(error.into());
                }
            }
        }
        let result = (|| {
            config::save(
                &std::path::PathBuf::from(format!("{}.bak", path.display())),
                &local,
            )?;
            config::save(&path, &incoming)?;
            Ok::<_, anyhow::Error>(incoming.clone())
        })();
        if result.is_err() && changed {
            use tauri_plugin_global_shortcut::GlobalShortcutExt;
            app.global_shortcut().unregister(incoming.shortcut())?;
            if !old.is_empty() {
                register_shortcut(&app, &old)?;
            }
        }
        let config = result.context("Import failed")?;
        if changed {
            *old = config.shortcut().into();
        }
        Ok(config.redacted())
    })())
}
