use crate::{
    Core,
    desktop::{self, Desktop},
    execute,
};
use mihomo_runtime::Action;
use serde_json::Value;
use std::sync::atomic::Ordering;
use tauri::{
    AppHandle, Emitter, Manager, Wry,
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{TrayIcon, TrayIconBuilder},
};

#[cfg(target_os = "macos")]
pub(crate) mod macos;

const ID: &str = "mihomo";
const MODES: [(&str, &str); 3] = [("rule", "Rule"), ("global", "Global"), ("direct", "Direct")];
const PAGE: usize = 24;

#[derive(Clone, PartialEq, Debug)]
#[cfg_attr(target_os = "macos", derive(serde::Serialize, serde::Deserialize))]
struct Group {
    name: String,
    members: Vec<String>,
    current: Option<String>,
    manual: bool,
}

// Retain labels and routing state only. Never put subscription URLs or
// credentials in native menus, event payloads or action identifiers.
#[derive(Clone, Default, PartialEq, Debug)]
#[cfg_attr(target_os = "macos", derive(serde::Serialize, serde::Deserialize))]
pub struct Model {
    running: bool,
    system: bool,
    tun: bool,
    automatic: bool,
    mode: String,
    active: Option<u32>,
    nodes: Vec<String>,
    groups: Vec<Group>,
    selected: String,
    generation: u64,
}

impl Model {
    fn merge(&mut self, status: &Value, result: Option<&Value>) {
        self.system = status["systemProxy"] == true;
        self.tun = status["tun"]["enabled"] == true;
        self.running = status["running"] == true;
        self.automatic = status["features"]["automatic"] == true;
        if !self.running {
            self.active = None;
            self.nodes.clear();
            self.groups.clear();
            self.selected.clear();
            self.mode.clear();
        } else if let Some(state) = result.filter(|s| s["version"].is_string()) {
            self.mode = state["mode"].as_str().unwrap_or_default().to_owned();
            self.selected = state["selected"].as_str().unwrap_or_default().to_owned();
            self.active = state["active"].as_u64().and_then(|id| id.try_into().ok());
            self.nodes = state["profiles"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|p| p["id"] == state["active"])
                .and_then(|p| p["nodes"].as_array())
                .into_iter()
                .flatten()
                .filter_map(|n| n["name"].as_str().map(str::to_owned))
                .collect();
            self.groups = state["groups"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
                .filter_map(|(i, g)| {
                    Some(Group {
                        name: g["name"].as_str()?.to_owned(),
                        members: g["members"]
                            .as_array()?
                            .iter()
                            .filter_map(|m| m.as_str().map(str::to_owned))
                            .collect(),
                        current: g["now"].as_str().map(str::to_owned),
                        manual: g["type"] == "select" && !(i == 0 && self.automatic),
                    })
                })
                .collect();
        }
    }

    fn update(&mut self, status: &Value, result: Option<&Value>) -> bool {
        let mut next = self.clone();
        next.merge(status, result);
        if *self == next {
            return false;
        }
        next.generation = self.generation.wrapping_add(1);
        *self = next;
        true
    }

    fn menu_id(&self, command: &str) -> String {
        format!("{}/{command}", self.generation)
    }

    fn action(&self, id: &str) -> Option<Action> {
        // A menu can remain open while another window command commits.
        // Never invert a new state in response to an old checkmark.
        let (generation, command) = id.split_once('/')?;
        if generation.parse::<u64>().ok()? != self.generation {
            return None;
        }
        match command {
            "power" => Some(if self.running {
                Action::Stop
            } else {
                Action::Start
            }),
            "system" if self.running || self.system => Some(Action::SystemProxy {
                enabled: !self.system,
            }),
            "tun" if self.running || self.tun => Some(Action::Tun { enabled: !self.tun }),
            _ if !self.running => None,
            _ => {
                if let Some(mode) = command.strip_prefix("mode/") {
                    return MODES
                        .iter()
                        .any(|(key, _)| *key == mode)
                        .then(|| Action::Mode { mode: mode.into() });
                }
                if let Some(path) = command.strip_prefix("group/") {
                    let (index, member) = path.split_once('/')?;
                    let group = self.groups.get(index.parse::<usize>().ok()?)?;
                    if !group.manual {
                        return None;
                    }
                    return Some(Action::SelectGroup {
                        id: self.active?,
                        group: group.name.clone(),
                        member: group.members.get(member.parse::<usize>().ok()?)?.clone(),
                    });
                }
                let index = command.strip_prefix("node/")?;
                let name = self.nodes.get(index.parse::<usize>().ok()?)?.clone();
                Some(Action::TraySelect {
                    id: self.active?,
                    name,
                })
            }
        }
    }

    fn summary(&self) -> String {
        if !self.running {
            return "Core stopped".into();
        }
        let mode = MODES
            .iter()
            .find(|(key, _)| *key == self.mode)
            .map(|(_, name)| *name)
            .unwrap_or("Running");
        if self.mode == "direct" {
            return "Direct mode".into();
        }
        let node = if self.automatic && self.active.is_some() {
            "Automatic routing"
        } else {
            self.selected.as_str()
        };
        format!("{mode} mode · {}", label(node))
    }
}

fn label(name: &str) -> String {
    let mut chars = name.chars().filter(|c| !c.is_control());
    let mut text = chars.by_ref().take(46).collect::<String>();
    if chars.next().is_some() {
        text.push('…');
    }
    if text.trim().is_empty() {
        text = "Unnamed node".into();
    }
    text.replace('&', "&&")
}

pub fn sync(app: &AppHandle, status: &Value, result: Option<&Value>) -> bool {
    let desktop = app.state::<Desktop>();
    let Ok(mut model) = desktop.model.lock() else {
        return false;
    };
    model.update(status, result)
}

fn item(app: &AppHandle, id: &str, text: &str) -> tauri::Result<MenuItem<Wry>> {
    MenuItem::with_id(app, format!("tray/{id}"), text, true, None::<&str>)
}
fn check(
    app: &AppHandle,
    id: &str,
    text: &str,
    enabled: bool,
    on: bool,
) -> tauri::Result<CheckMenuItem<Wry>> {
    CheckMenuItem::with_id(app, format!("tray/{id}"), text, enabled, on, None::<&str>)
}

fn append_members(
    app: &AppHandle,
    parent: &Submenu<Wry>,
    members: &[String],
    current: Option<&str>,
    manual: bool,
    id: impl Fn(usize) -> String,
) -> tauri::Result<()> {
    for (page, chunk) in members.chunks(PAGE).enumerate() {
        let offset = page * PAGE;
        let list = if members.len() > PAGE {
            Submenu::new(
                app,
                format!("{} – {}", offset + 1, offset + chunk.len()),
                true,
            )?
        } else {
            parent.clone()
        };
        for (i, name) in chunk.iter().enumerate() {
            list.append(&check(
                app,
                &id(offset + i),
                &label(name),
                manual,
                Some(name.as_str()) == current,
            )?)?;
        }
        if members.len() > PAGE {
            parent.append(&list)?;
        }
    }
    Ok(())
}

fn menu(app: &AppHandle, model: &Model, autostart: Option<bool>) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::new(app, model.summary(), false, None::<&str>)?)?;
    menu.append(&item(app, "show", "Show Kashton")?)?;
    menu.append(&item(app, "hide", "Hide to Tray")?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let modes = Submenu::new(app, "Proxy Mode", model.running)?;
    for (mode, title) in MODES {
        modes.append(&check(
            app,
            &model.menu_id(&format!("mode/{mode}")),
            title,
            true,
            mode == model.mode,
        )?)?;
    }
    menu.append(&modes)?;
    let available = !model.nodes.is_empty() || !model.groups.is_empty();
    let title = if !available {
        "No nodes available"
    } else if model.automatic && model.groups.is_empty() {
        "Select Node (Manual Mode)"
    } else {
        "Select Node"
    };
    let nodes = Submenu::new(app, title, model.running && available)?;
    for (index, group) in model.groups.iter().enumerate() {
        let mut title = label(&group.name);
        if !group.manual {
            title.push_str(" (Auto)");
        }
        let list = Submenu::new(app, title, !group.members.is_empty())?;
        append_members(
            app,
            &list,
            &group.members,
            group.current.as_deref(),
            group.manual,
            |i| model.menu_id(&format!("group/{index}/{i}")),
        )?;
        nodes.append(&list)?;
    }
    if !model.nodes.is_empty() {
        let list = if model.groups.is_empty() {
            nodes.clone()
        } else {
            nodes.append(&PredefinedMenuItem::separator(app)?)?;
            let title = if model.automatic {
                "All Nodes (Manual Mode)"
            } else {
                "All Nodes"
            };
            let list = Submenu::new(app, title, true)?;
            nodes.append(&list)?;
            list
        };
        append_members(
            app,
            &list,
            &model.nodes,
            (!model.automatic).then_some(model.selected.as_str()),
            true,
            |i| model.menu_id(&format!("node/{i}")),
        )?;
    }
    menu.append(&nodes)?;
    menu.append(&check(
        app,
        &model.menu_id("system"),
        "System Proxy",
        model.running || model.system,
        model.system,
    )?)?;
    menu.append(&check(
        app,
        &model.menu_id("tun"),
        "TUN Mode",
        model.running || model.tun,
        model.tun,
    )?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&check(
        app,
        if autostart == Some(true) {
            "login/off"
        } else {
            "login/on"
        },
        "Launch at Login",
        autostart.is_some(),
        autostart == Some(true),
    )?)?;
    menu.append(&item(
        app,
        &model.menu_id("power"),
        if model.running {
            "Stop Core"
        } else {
            "Start Core"
        },
    )?)?;
    menu.append(&item(app, "quit", "Quit Kashton")?)?;
    Ok(menu)
}

#[cfg(target_os = "macos")]
fn set_menu(
    tray: &TrayIcon<Wry>,
    menu: impl tauri::menu::ContextMenu + 'static,
) -> tauri::Result<()> {
    let bound = tray.with_inner_tray_icon(move |inner| {
        unsafe extern "C" {
            fn desktop_bind_status_menu(
                status: *const std::ffi::c_void,
                menu: *mut std::ffi::c_void,
            ) -> bool;
        }
        let menu = menu.inner_context_owned();
        let Some(status) = inner.ns_status_item() else {
            return false;
        };
        // Both handles are valid on the AppKit thread. Keep the previous
        // menu's Rust handlers alive until its native replacement is attached.
        let bound = unsafe {
            desktop_bind_status_menu(std::ptr::from_ref(&*status).cast(), menu.ns_menu())
        };
        if bound {
            inner.set_menu(Some(menu));
        }
        bound
    })?;
    if !bound {
        return Err(std::io::Error::other("Could not attach the macOS status menu").into());
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn set_menu(tray: &TrayIcon<Wry>, menu: Menu<Wry>) -> tauri::Result<()> {
    tray.set_menu(Some(menu))
}

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    match macos::start(app) {
        Ok(()) => return Ok(()),
        Err(e) => eprintln!("Menu agent unavailable, using the in-process tray. {e}"),
    }
    install_local(app, desktop::preferences(app).autostart, dispatch)
}

fn install_local(
    app: &AppHandle,
    autostart: Option<bool>,
    handle: fn(&AppHandle, &str),
) -> tauri::Result<()> {
    let builder = TrayIconBuilder::with_id(ID);
    #[cfg(target_os = "macos")]
    let builder = builder.icon_templated(tauri::include_image!("icons/tray-template.png"));
    #[cfg(not(target_os = "macos"))]
    let builder = builder.icon(tauri::include_image!("icons/32x32.png"));
    let initial = menu(app, &Model::default(), autostart)?;
    #[cfg(not(target_os = "macos"))]
    let builder = builder.menu(&initial);
    let builder = builder
        .tooltip("Kashton")
        .show_menu_on_left_click(!cfg!(windows))
        .on_menu_event(move |app, event| {
            if let Some(id) = event.id().as_ref().strip_prefix("tray/") {
                handle(app, id);
            }
        });
    #[cfg(windows)]
    let builder = builder.on_tray_icon_event(|tray, event| {
        use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            desktop::show(tray.app_handle());
        }
    });
    #[cfg(target_os = "macos")]
    if let Err(error) = set_menu(&builder.build(app)?, initial) {
        app.remove_tray_by_id(ID);
        return Err(error);
    }
    #[cfg(not(target_os = "macos"))]
    builder.build(app)?;
    Ok(())
}

pub fn redraw(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    if macos::refresh(app) {
        return;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let state = handle.state::<Desktop>();
        let Ok(model) = state.model.lock().map(|m| m.clone()) else {
            return;
        };
        redraw_local(&handle, &model, desktop::preferences(&handle).autostart);
    });
}

fn redraw_local(handle: &AppHandle, model: &Model, autostart: Option<bool>) {
    let Some(tray) = handle.tray_by_id(ID) else {
        return;
    };
    if let Err(err) = menu(handle, model, autostart).and_then(|m| set_menu(&tray, m)) {
        eprintln!("Unable to update the tray menu. {err}");
    }
    let _ = tray.set_tooltip(Some(format!(
        "Kashton · {}",
        model.summary().replace("&&", "&")
    )));
}

pub fn notify(app: &AppHandle, error: Option<String>) {
    let _ = app.emit("tray-update", &error);
    if error.is_some() {
        desktop::show(app);
    }
}

pub fn quit(app: &AppHandle) {
    if app.state::<Desktop>().quitting.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Drop joins the owned processes before exiting. An unreadable backup
        // stays on disk for recovery and must not trap the user in a quit loop.
        let runtime = app
            .state::<Core>()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        drop(runtime);
        app.exit(0);
    });
}

fn dispatch(app: &AppHandle, id: &str) {
    let desktop = app.state::<Desktop>();
    if desktop.quitting.load(Ordering::Relaxed) {
        return;
    }
    match id {
        "show" => return desktop::show(app),
        "hide" => {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.hide();
            }
            return;
        }
        "quit" => return quit(app),
        _ => {}
    }
    if desktop.busy.swap(true, Ordering::AcqRel) {
        redraw(app);
        return;
    }
    let id = id.to_owned();
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        let login = matches!(id.as_str(), "login/on" | "login/off");
        let result = if login {
            desktop::update(&app, Some("autostart"), Some(id == "login/on"))
        } else {
            execute(&app, crate::Request::Menu(&id))
        };
        state.busy.store(false, Ordering::Release);
        // Native check items toggle immediately, even when the command fails.
        if result.is_err() {
            redraw(&app);
        }
        if !login || result.is_err() {
            notify(&app, result.err());
        }
    });
}

pub fn action(app: &AppHandle, id: &str) -> Result<Action, String> {
    app.state::<Desktop>()
        .model
        .lock()
        .ok()
        .and_then(|m| m.action(id))
        .ok_or_else(|| "The tray menu changed. Select the item again.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_current_subscription_is_selectable_and_stale_clicks_are_rejected() {
        let mut model = Model::default();
        let status = json!({"running":true});
        let mut snapshot = json!({
            "version":"v1","mode":"global","selected":"A & B","active":2,
            "profiles":[
                {"id":1,"nodes":[{"name":"other"}]},
                {"id":2,"url":"https://private.example/token","nodes":[{"name":"A & B"}]}
            ]
        });
        assert!(model.update(&status, Some(&snapshot)));
        assert!(!model.update(&status, None));
        assert_eq!(model.nodes, ["A & B"]);
        assert!(!format!("{model:?}").contains("private.example"));
        let id = model.menu_id("node/0");
        assert!(
            matches!(model.action(&id), Some(Action::TraySelect { id:2, name }) if name=="A & B")
        );
        assert!(model.action(&model.menu_id("node/1")).is_none());
        snapshot["active"] = json!(1);
        assert!(model.update(&status, Some(&snapshot)));
        assert!(model.action(&id).is_none());
        assert_eq!(model.nodes, ["other"]);
    }

    #[test]
    fn group_menu_selects_the_exact_group_and_rejects_stale_or_automatic_choices() {
        let mut model = Model::default();
        let mut state = json!({
            "version":"v1", "active":4, "mode":"rule", "selected":"Tokyo",
            "profiles":[{"id":4, "nodes":[{"name":"Tokyo"}]}],
            "groups":[
                {"name":"Main","type":"select","members":["Region","Tokyo"],"now":"Region"},
                {"name":"Video / Music","type":"select","members":["Tokyo","DIRECT","Region"],"now":"Tokyo"},
                {"name":"Region","type":"url-test","members":["Tokyo"],"now":"Tokyo"}
            ]
        });
        let status = json!({"running":true});
        model.update(&status, Some(&state));
        let select = model.menu_id("group/1/2");
        assert!(
            matches!(model.action(&select), Some(Action::SelectGroup { id:4, group, member })
            if group == "Video / Music" && member == "Region")
        );
        assert!(
            matches!(model.action(&model.menu_id("group/1/1")), Some(Action::SelectGroup { member, .. }) if member == "DIRECT")
        );
        for command in [
            "group/2/0",
            "group/0/2",
            "group/7/0",
            "group/1",
            "group/1/0/2",
        ] {
            assert!(model.action(&model.menu_id(command)).is_none());
        }
        state["groups"][1]["now"] = json!("DIRECT");
        assert!(model.update(&status, Some(&state)));
        assert!(model.action(&select).is_none());
        assert_eq!(model.groups[1].current.as_deref(), Some("DIRECT"));
        model.update(
            &json!({"running":true,"features":{"automatic":true}}),
            Some(&state),
        );
        assert!(model.action(&model.menu_id("group/0/0")).is_none());
        assert!(model.action(&model.menu_id("group/1/0")).is_some());
        assert!(model.action(&model.menu_id("node/0")).is_some());
        model.update(&json!({"running":false}), None);
        assert!(model.groups.is_empty());
    }

    #[test]
    fn switches_follow_runtime_status_and_stop_clears_node_actions() {
        let mut model = Model::default();
        let state = json!({"version":"v1","active":3,"mode":"rule","profiles":[{"id":3,"nodes":[{"name":"one"}]}]});
        model.update(
            &json!({"running":true,"systemProxy":true,"features":{"automatic":true}}),
            Some(&state),
        );
        assert_eq!(model.summary(), "Rule mode · Automatic routing");
        assert!(matches!(
            model.action(&model.menu_id("system")),
            Some(Action::SystemProxy { enabled: false })
        ));
        assert!(matches!(
            model.action(&model.menu_id("tun")),
            Some(Action::Tun { enabled: true })
        ));
        assert!(
            matches!(model.action(&model.menu_id("mode/direct")), Some(Action::Mode { mode }) if mode=="direct")
        );
        assert!(model.action(&model.menu_id("mode/unknown")).is_none());
        model.update(&json!({"running":false,"systemProxy":true}), None);
        assert!(model.nodes.is_empty());
        assert!(model.action(&model.menu_id("mode/global")).is_none());
        assert!(model.action(&model.menu_id("tun")).is_none());
        assert!(matches!(
            model.action(&model.menu_id("system")),
            Some(Action::SystemProxy { enabled: false })
        ));
        assert!(matches!(
            model.action(&model.menu_id("power")),
            Some(Action::Start)
        ));
    }

    #[test]
    fn old_menu_cannot_reverse_a_new_toggle() {
        let mut model = Model::default();
        model.update(&json!({"running":true}), None);
        let id = model.menu_id("tun");
        assert!(matches!(
            model.action(&id),
            Some(Action::Tun { enabled: true })
        ));
        model.update(&json!({"running":true,"tun":{"enabled":true}}), None);
        assert!(model.action(&id).is_none());
        assert!(matches!(
            model.action(&model.menu_id("tun")),
            Some(Action::Tun { enabled: false })
        ));
    }

    #[test]
    fn menu_labels_strip_controls_and_escape_mnemonics() {
        assert_eq!(label("A\0\n&B"), "A&&B");
        assert_eq!(label("\t"), "Unnamed node");
        assert_eq!(label(&"香".repeat(50)), format!("{}…", "香".repeat(46)));
    }
}
