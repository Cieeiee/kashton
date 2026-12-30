// A regular Dock app's menu can track clicks while its backing window stays
// in a different Space. A windowless accessory owns only the status item.
// The regular app retains the Dock icon, windows, network state and commands.
use super::{Desktop, Model, desktop, dispatch, install_local, redraw_local};
use std::{
    io::{self, BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::{atomic::Ordering, mpsc},
    thread,
    time::Duration,
};
use tauri::{AppHandle, Manager};

type Snapshot = (Model, Option<bool>);

pub(crate) struct Agent {
    child: Child,
    refresh: mpsc::SyncSender<()>,
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(super) fn start(app: &AppHandle) -> io::Result<()> {
    let (refresh, pending) = mpsc::sync_channel(1);
    let child = Command::new(std::env::current_exe()?)
        .arg("--menu-agent")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut agent = Agent { child, refresh };
    let mut input = agent.child.stdin.take().unwrap();
    let output = BufReader::new(agent.child.stdout.take().unwrap());
    let (ready, started) = mpsc::channel();
    let handle = app.clone();
    thread::spawn(move || {
        let mut lines = output.lines().map_while(Result::ok);
        if !lines.any(|s| s == "menu-ready") || ready.send(()).is_err() {
            return;
        }
        for line in lines {
            if let Some(id) = line.strip_prefix("menu-action:") {
                let app = handle.clone();
                let id = id.to_owned();
                let _ = handle.run_on_main_thread(move || dispatch(&app, &id));
            }
        }
        // Never strand a hidden window if the accessory exited unexpectedly.
        let app = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            let state = app.state::<Desktop>();
            if state.quitting.load(Ordering::Acquire) {
                return;
            }
            stop(&app);
            if install_local(&app, desktop::preferences(&app).autostart, dispatch).is_ok() {
                super::redraw(&app);
            } else {
                state.ready.store(false, Ordering::Release);
                desktop::show(&app);
            }
        });
    });
    started
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| io::Error::other("Menu agent failed to start"))?;
    let handle = app.clone();
    thread::spawn(move || {
        // Coalesce redraws and never block the UI thread on a full pipe.
        while pending.recv().is_ok() {
            let state = handle.state::<Desktop>();
            let model = state
                .model
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            let snapshot: Snapshot = (model, desktop::preferences(&handle).autostart);
            let Ok(mut bytes) = serde_json::to_vec(&snapshot) else {
                break;
            };
            bytes.push(b'\n');
            if input.write_all(&bytes).is_err() {
                break;
            }
        }
    });
    let _ = agent.refresh.try_send(());
    *app.state::<Desktop>().menu_agent.lock().unwrap() = Some(agent);
    Ok(())
}

pub(super) fn refresh(app: &AppHandle) -> bool {
    let state = app.state::<Desktop>();
    let guard = state.menu_agent.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(agent) = guard.as_ref() {
        let _ = agent.refresh.try_send(());
        return true;
    }
    false
}

pub(crate) fn stop(app: &AppHandle) {
    let state = app.state::<Desktop>();
    let agent = state
        .menu_agent
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take();
    drop(agent);
}

pub(crate) fn run(mut context: tauri::Context<tauri::Wry>) {
    context.config_mut().app.windows.clear();
    let mut app = tauri::Builder::default()
        .activate_ignoring_other_apps(false)
        .setup(|app| {
            install_local(app.handle(), None, |_, id| println!("menu-action:{id}"))?;
            println!("menu-ready");
            let handle = app.handle().clone();
            thread::spawn(move || {
                for line in io::stdin().lock().lines().map_while(Result::ok) {
                    let Ok((model, login)) = serde_json::from_str::<Snapshot>(&line) else {
                        break;
                    };
                    let app = handle.clone();
                    if handle
                        .run_on_main_thread(move || redraw_local(&app, &model, login))
                        .is_err()
                    {
                        break;
                    }
                }
                // A closed pipe also covers a crashed parent, including while
                // AppKit is running a nested menu tracking loop.
                std::process::exit(0);
            });
            Ok(())
        })
        .build(context)
        .expect("Unable to initialize the menu bar");
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    app.run(|_, _| {});
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn snapshot_keeps_menu_labels_and_generation_without_profile_credentials() {
        let mut model = Model::default();
        model.update(
            &json!({"running":true}),
            Some(&json!({
                "version":"test", "active":1, "mode":"rule",
                "profiles":[{"id":1,"url":"https://example.org/private","nodes":[{"name":"A"}]}],
                "groups":[{"name":"Main","type":"select","members":["A","B\nC"],"now":"A"}]
            })),
        );
        let message = serde_json::to_string(&(model.clone(), Some(false))).unwrap();
        assert!(!message.contains("private"));
        assert_eq!(message.lines().count(), 1);
        let (received, login): Snapshot = serde_json::from_str(&message).unwrap();
        assert_eq!(received, model);
        assert_eq!(login, Some(false));
        assert!(model.action(&received.menu_id("group/0/1")).is_some());
    }
}
