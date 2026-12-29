use mihomo_runtime::{Action, Runtime};
use std::sync::{Arc, Mutex};
use tauri::Manager;

type Core = Arc<Mutex<Runtime>>;

#[tauri::command]
async fn mihomo(
    state: tauri::State<'_, Core>,
    action: Action,
) -> Result<serde_json::Value, String> {
    let core = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let executable = std::env::current_exe().map_err(|_| "无法定位应用程序")?;
        let binary = executable.with_file_name(if cfg!(windows) {
            "mihomo.exe"
        } else {
            "mihomo"
        });
        core.lock()
            .map_err(|_| "内核管理器不可用")?
            .run(&binary, action)
    })
    .await
    .map_err(|_| "内核任务异常退出")?
}

pub fn run() {
    tauri::Builder::default()
        .manage(Core::default())
        .invoke_handler(tauri::generate_handler![mihomo])
        .build(tauri::generate_context!())
        .expect("failed to run Mihomo Desktop")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                if let Ok(mut runtime) = app.state::<Core>().lock() {
                    *runtime = Runtime::default();
                }
            }
        });
}
