use crate::tray;
use serde_json::{Value, json};
use std::{
    fs, io,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{AppHandle, Emitter, Manager, Window, WindowEvent};
use tauri_plugin_autostart::ManagerExt;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preferences {
    pub minimize: bool,
    pub close: bool,
    pub autostart: Option<bool>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            minimize: true,
            close: true,
            autostart: None,
        }
    }
}

impl Preferences {
    fn load(path: &Path) -> Self {
        let mut prefs = Self::default();
        if let Ok(file) = fs::File::open(path)
            && let Ok(value) = serde_json::from_reader::<_, Value>(file)
        {
            prefs.minimize = value["minimize"].as_bool().unwrap_or(true);
            prefs.close = value["close"].as_bool().unwrap_or(true);
        }
        prefs
    }

    fn save(self, path: &Path) -> io::Result<()> {
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(
            &mut tmp,
            &json!({"minimize":self.minimize,"close":self.close}),
        )?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }
}

#[derive(Default)]
pub struct Desktop {
    prefs: Mutex<Preferences>,
    pub ready: AtomicBool,
    pub quitting: AtomicBool,
    pub busy: AtomicBool,
    pub model: Mutex<tray::Model>,
    #[cfg(target_os = "macos")]
    pub menu_agent: Mutex<Option<tray::macos::Agent>>,
}

#[cfg(target_os = "macos")]
static MINIMIZE: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "macos")]
extern "C" fn minimize_enabled() -> bool {
    MINIMIZE.load(Ordering::Relaxed)
}

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if window.label() != "main" {
        return;
    }
    let Some(state) = window.try_state::<Desktop>() else {
        return;
    };
    if !state.ready.load(Ordering::Relaxed) || state.quitting.load(Ordering::Relaxed) {
        return;
    }
    let Ok(prefs) = state.prefs.lock().map(|prefs| *prefs) else {
        return;
    };
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            if !prefs.close || window.hide().is_err() {
                tray::quit(window.app_handle());
            }
        }
        #[cfg(windows)]
        WindowEvent::Resized(_) if prefs.minimize && window.is_minimized().unwrap_or(false) => {
            let _ = window.hide();
        }
        _ => {}
    }
}

pub fn preferences(app: &AppHandle) -> Preferences {
    let state = app.state::<Desktop>();
    *state.prefs.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn setup(app: &AppHandle) -> tauri::Result<bool> {
    let state = app.state::<Desktop>();
    let mut prefs = Preferences::load(&app.path().app_local_data_dir()?.join("desktop.json"));
    prefs.autostart = app.autolaunch().is_enabled().ok();
    *state.prefs.lock().unwrap_or_else(|p| p.into_inner()) = prefs;
    let ready = match tray::install(app) {
        Ok(()) => true,
        Err(err) => {
            eprintln!("Unable to create the system tray. Using standard window behavior. {err}");
            false
        }
    };
    state.ready.store(ready, Ordering::Relaxed);
    #[cfg(target_os = "macos")]
    if ready && let Some(window) = app.get_webview_window("main") {
        unsafe extern "C" {
            fn desktop_watch_minimize(
                window: *mut std::ffi::c_void,
                enabled: extern "C" fn() -> bool,
            );
        }
        MINIMIZE.store(prefs.minimize, Ordering::Relaxed);
        // setup runs on the AppKit main thread. The observer uses a static
        // callback and is scoped to this process's one main window.
        unsafe {
            desktop_watch_minimize(window.ns_window()?, minimize_enabled);
        }
    }
    let hidden = ready && std::env::args_os().any(|arg| arg == "--autostart");
    if !hidden {
        show(app);
    }
    Ok(hidden)
}

pub fn update(app: &AppHandle, key: Option<&str>, enabled: Option<bool>) -> Result<Value, String> {
    let state = app.state::<Desktop>();
    let ready = state.ready.load(Ordering::Relaxed);
    let mut prefs = state
        .prefs
        .lock()
        .map_err(|_| "Unable to read desktop preferences")?;
    let old = *prefs;
    let mut next = old;
    match (key, enabled) {
        (None, None) => next.autostart = app.autolaunch().is_enabled().ok(),
        (Some("autostart"), Some(on)) => {
            let manager = app.autolaunch();
            let result = if on {
                manager.enable()
            } else {
                manager.disable()
            };
            result
                .map_err(|_| "Unable to update launch at login. Check login item permissions.")?;
            next.autostart = manager.is_enabled().ok();
            if next.autostart != Some(on) {
                return Err("The system did not confirm the change. Check login items.".into());
            }
        }
        (Some(key @ ("minimize" | "close")), Some(on)) if ready => {
            if key == "minimize" {
                next.minimize = on;
            } else {
                next.close = on;
            }
            let path = app
                .path()
                .app_local_data_dir()
                .map_err(|_| "Unable to locate the desktop preferences directory")?
                .join("desktop.json");
            next.save(&path)
                .map_err(|_| "Unable to save desktop preferences")?;
            #[cfg(target_os = "macos")]
            MINIMIZE.store(next.minimize, Ordering::Relaxed);
        }
        _ => return Err("The system tray is unavailable or the settings are invalid".into()),
    }
    *prefs = next;
    drop(prefs);
    let value = json!({"tray":ready,"minimize":ready && next.minimize,"close":ready && next.close,"autostart":next.autostart});
    if old != next {
        let _ = app.emit("desktop-settings", &value);
        if next.autostart != old.autostart {
            tray::redraw(app);
        }
    }
    Ok(value)
}

#[tauri::command]
pub async fn desktop_settings(
    app: AppHandle,
    key: Option<String>,
    enabled: Option<bool>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || update(&app, key.as_deref(), enabled))
        .await
        .map_err(|_| "The desktop settings task stopped unexpectedly")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persists_window_behavior_separately_from_os_login_item() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("desktop.json");
        assert_eq!(Preferences::load(&path), Preferences::default());
        let prefs = Preferences {
            minimize: false,
            close: true,
            autostart: Some(true),
        };
        prefs.save(&path).unwrap();
        assert_eq!(
            Preferences::load(&path),
            Preferences {
                autostart: None,
                ..prefs
            }
        );
        fs::write(&path, "broken").unwrap();
        assert_eq!(Preferences::load(&path), Preferences::default());
    }
}
