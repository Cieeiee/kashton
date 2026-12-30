mod desktop;
mod tray;
mod updates;
use desktop::{Desktop, desktop_settings};
use mihomo_runtime::{Action, Api, GfwSettings, GfwUpdate, Runtime};
use std::sync::{Arc, Mutex, atomic::Ordering};
use tauri::{Emitter, Manager};

type Core = Arc<Mutex<Option<Runtime>>>;

#[tauri::command]
async fn controller(
    app: tauri::AppHandle,
    state: tauri::State<'_, Core>,
    api: Api,
) -> Result<serde_json::Value, String> {
    let core = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let call = core
            .lock()
            .map_err(|_| "Core manager unavailable")?
            .as_mut()
            .ok_or("Start Mihomo first")?
            .prepare(api)?;
        call.execute(app.path().download_dir().ok().as_deref())
    })
    .await
    .map_err(|_| "Core request stopped unexpectedly")?
}

#[tauri::command]
async fn test_node(
    state: tauri::State<'_, Core>,
    id: u32,
    name: String,
) -> Result<serde_json::Value, String> {
    let core = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let probe = core
            .lock()
            .map_err(|_| "Core manager unavailable")?
            .as_mut()
            .ok_or("Start Mihomo first")?
            .node_probe(id, &name)?;
        probe.run()
    })
    .await
    .map_err(|_| "Latency test stopped unexpectedly")?
}

enum Request<'a> {
    Initialize,
    Window(Action),
    Menu(&'a str),
}

// Both entry points serialize operations on the same Runtime. Resolve menu IDs
// only after acquiring that lock to reject events from an old subscription.
fn execute(app: &tauri::AppHandle, request: Request<'_>) -> Result<serde_json::Value, String> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Unable to locate the application data directory")?
        .join("runtime");
    let executable = std::env::current_exe().map_err(|_| "Unable to locate Kashton")?;
    let binary = executable.with_file_name(if cfg!(windows) {
        "mihomo.exe"
    } else {
        "mihomo"
    });
    let core = app.state::<Core>();
    let mut guard = core.lock().map_err(|_| "Core manager unavailable")?;
    if app.state::<Desktop>().quitting.load(Ordering::Relaxed) {
        return Err("Kashton is quitting".into());
    }
    let from_menu = matches!(request, Request::Menu(_));
    let action = match request {
        // A hidden login launch and a newly loaded webview can arrive in either order.
        // Only the first one starts the core. Reopening a stopped session leaves it stopped.
        Request::Initialize if guard.is_some() => Action::Snapshot,
        Request::Initialize => Action::Start,
        Request::Window(action) => action,
        Request::Menu(id) => tray::action(app, id)?,
    };
    let runtime = match guard.as_mut() {
        Some(runtime) => runtime,
        None => guard.insert(Runtime::open_guarded(&dir)?),
    };
    let poll = matches!(action, Action::Poll);
    let result = runtime.run(&binary, action);
    let changed =
        (!poll || result.is_err()) && tray::sync(app, &runtime.status(), result.as_ref().ok());
    drop(guard);
    if changed || from_menu {
        tray::redraw(app);
    }
    result
}

#[tauri::command]
async fn initialize(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || execute(&app, Request::Initialize))
        .await
        .map_err(|_| "Core initialization stopped unexpectedly")?
}

#[tauri::command]
async fn mihomo(app: tauri::AppHandle, action: Action) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || execute(&app, Request::Window(action)))
        .await
        .map_err(|_| "Core task stopped unexpectedly")?
}

fn finish_gfw(app: &tauri::AppHandle, job: GfwUpdate) -> Result<serde_json::Value, String> {
    let download = job.fetch();
    let core = app.state::<Core>();
    let mut guard = core.lock().map_err(|_| "Core manager unavailable")?;
    let runtime = guard.as_mut().ok_or("The core has stopped.")?;
    let result = runtime.finish_gfw_update(download);
    let changed = tray::sync(app, &runtime.status(), result.as_ref().ok());
    drop(guard);
    if changed {
        tray::redraw(app);
    }
    result
}

#[tauri::command]
async fn update_gfw_list(
    app: tauri::AppHandle,
    settings: GfwSettings,
    refresh: bool,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let job = app
            .state::<Core>()
            .lock()
            .map_err(|_| "Core manager unavailable")?
            .as_mut()
            .ok_or("Start Mihomo first")?
            .begin_gfw_update(settings, refresh)?;
        finish_gfw(&app, job)
    })
    .await
    .map_err(|_| "GFWList update stopped unexpectedly.")?
}

// Hidden webviews may suspend JS timers. Keep recovery independent of rendering.
fn supervise(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if app.state::<Desktop>().quitting.load(Ordering::Relaxed) {
                continue;
            }
            let core = app.state::<Core>();
            let Ok(mut guard) = core.try_lock() else {
                continue;
            };
            if let Some(runtime) = guard.as_mut()
                && let Err(error) = runtime.check_health()
            {
                tray::sync(&app, &runtime.status(), None);
                drop(guard);
                tray::redraw(&app);
                tray::notify(&app, Some(error));
            } else if let Some(job) = guard.as_mut().and_then(Runtime::scheduled_gfw_update) {
                let app = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let _ = app.emit("gfw-list-updating", true);
                    let _ = finish_gfw(&app, job);
                    let _ = app.emit("gfw-list-updating", false);
                });
            }
        }
    });
}

pub fn run() {
    let context = tauri::generate_context!();
    #[cfg(target_os = "macos")]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--menu-agent")) {
        return tray::macos::run(context);
    }
    let builder = tauri::Builder::default();
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
        if !args.iter().any(|arg| arg == "--autostart") {
            desktop::show(app);
        }
    }));
    builder
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name("Kashton")
                .arg("--autostart")
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updates::Updates::default())
        .manage(Core::default())
        .manage(Desktop::default())
        .setup(|app| {
            let hidden = desktop::setup(app.handle())?;
            if hidden {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn_blocking(move || {
                    if let Err(error) = execute(&handle, Request::Initialize) {
                        tray::notify(&handle, Some(error));
                    }
                });
            }
            supervise(app.handle().clone());
            Ok(())
        })
        .on_window_event(desktop::on_window_event)
        .invoke_handler(tauri::generate_handler![
            initialize,
            mihomo,
            test_node,
            controller,
            update_gfw_list,
            desktop_settings,
            updates::check_app_update,
            updates::download_app_update,
            updates::install_app_update
        ])
        .build(context)
        .expect("failed to run Kashton")
        .run(|app, event| match event {
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => desktop::show(app),
            tauri::RunEvent::Exit => {
                app.state::<Desktop>()
                    .quitting
                    .store(true, Ordering::Relaxed);
                #[cfg(target_os = "macos")]
                tray::macos::stop(app);
                let core = app.state::<Core>();
                let mut runtime = core.lock().unwrap_or_else(|e| e.into_inner());
                *runtime = None;
            }
            _ => {}
        });
}
