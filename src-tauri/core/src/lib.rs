mod api;
mod gfwlist;
pub use gfwlist::{GfwSettings, GfwUpdate};
mod maintenance;
mod streams;
pub use api::{Api, ApiCall};
mod probe;
mod process;
mod proxy;
mod recovery;
mod resources;
#[cfg(target_os = "macos")]
pub use recovery::watch_kernel;
pub use recovery::watch_network;
mod routing;
mod settings;
mod storage;
mod tun;
pub use tun::TunSettings;
#[cfg(any(windows, target_os = "macos"))]
pub use tun::tun_worker;

pub use probe::NodeProbe;
use proxy::{Settings, SystemProxy};
pub use settings::{LogLevel, Preferences};
use storage::Storage;

use process::Kernel;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use uuid::Uuid;

type Result<T> = std::result::Result<T, String>;

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Profile {
    id: u32,
    name: String,
    url: String,
    #[serde(default)]
    cache: String,
    #[serde(default)]
    selected: Option<String>,
    #[serde(default)]
    choices: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    usage: Value,
    #[serde(skip)]
    routing: std::sync::Arc<routing::Routing>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Action {
    Start,
    Snapshot,
    Stop,
    RepairNetwork,
    Poll,
    Transport {
        ws: bool,
    },
    DisconnectAll,
    DisableRule {
        index: u32,
        disabled: bool,
    },
    Restart,
    Upgrade {
        alpha: bool,
        force: bool,
    },
    RestoreBundled,
    Features {
        features: Features,
    },
    Status,
    Settings {
        settings: Preferences,
    },
    Tun {
        enabled: bool,
    },
    TunSettings {
        settings: TunSettings,
    },
    SystemProxy {
        enabled: bool,
    },
    Configure {
        profiles: Vec<Profile>,
        active: Option<u32>,
    },
    Refresh {
        id: Option<u32>,
    },
    Mode {
        mode: String,
    },
    Select {
        name: String,
    },
    SelectGroup {
        id: u32,
        group: String,
        member: String,
    },
    TraySelect {
        id: u32,
        name: String,
    },
    Disconnect {
        ids: Vec<String>,
    },
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Features {
    dns: bool,
    automatic: bool,
    direct_domains: String,
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Sources {
    #[serde(default, rename = "gfwList")]
    gfw_list: gfwlist::Source,
    #[serde(default)]
    tun: TunSettings,
    #[serde(default)]
    features: Features,
    #[serde(default)]
    settings: Preferences,
    mode: Option<String>,
    profiles: Vec<Profile>,
    active: Option<u32>,
}

fn valid_cache(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|uuid| uuid.to_string() == id)
}

impl Sources {
    fn validate(&self) -> Result<()> {
        self.settings.validate()?;
        self.tun.validate()?;
        if !self.features.direct_domains.is_empty() {
            let url = url::Url::parse(&self.features.direct_domains)
                .map_err(|_| "Invalid rule set URL")?;
            if !matches!(url.scheme(), "https" | "http") || !url.has_host() {
                return Err("Rule sets require an HTTP or HTTPS URL".into());
            }
        }
        if !matches!(
            self.mode.as_deref(),
            None | Some("rule" | "global" | "direct")
        ) {
            return Err("Unknown proxy mode".into());
        }
        if self.profiles.is_empty() != self.active.is_none()
            || self
                .active
                .is_some_and(|id| !self.profiles.iter().any(|p| p.id == id))
        {
            return Err("Select a valid subscription".into());
        }
        let mut ids = std::collections::HashSet::new();
        let mut urls = std::collections::HashSet::new();
        let mut caches = std::collections::HashSet::new();
        for p in &self.profiles {
            let url = url::Url::parse(&p.url).map_err(|_| "Invalid subscription URL")?;
            let scheme = p.url.split_once("://").map(|(s, _)| s.to_ascii_lowercase());
            if !matches!(scheme.as_deref(), Some("https" | "http"))
                || !url.has_host()
                || !urls.insert(url)
                || !ids.insert(p.id)
                || p.name.trim().is_empty()
                || !valid_cache(&p.cache)
                || !caches.insert(&p.cache)
            {
                return Err("Invalid or duplicate subscription configuration".into());
            }
        }
        Ok(())
    }

    fn configured(&self, mut profiles: Vec<Profile>, active: Option<u32>) -> Result<Self> {
        for profile in &mut profiles {
            // Never trust a cache filename or selection received over IPC.
            let old = self.profiles.iter().find(|old| old.url == profile.url);
            profile.cache = old
                .map(|p| p.cache.clone())
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            profile.selected = old.and_then(|p| p.selected.clone());
            profile.choices = old.map(|p| p.choices.clone()).unwrap_or_default();
            profile.usage = old.map(|p| p.usage.clone()).unwrap_or_default();
            profile.routing = old.map(|p| p.routing.clone()).unwrap_or_default();
        }
        let next = Self {
            gfw_list: self.gfw_list.clone(),
            settings: self.settings,
            tun: self.tun.clone(),
            features: self.features.clone(),
            profiles,
            active,
            mode: self.mode.clone(),
        };
        next.validate()?;
        Ok(next)
    }

    fn apply(&mut self, kernel: &Kernel) -> Result<Value> {
        self.apply_with_target(kernel, api::TEST_URL)
    }

    fn apply_with_target(&mut self, kernel: &Kernel, target: &str) -> Result<Value> {
        let mut config = kernel.config(self.mode.as_deref().unwrap_or("rule"), self.settings);
        if self.features.dns {
            config["dns"] = json!({"enable":true,"nameserver":["system"],"enhanced-mode":"redir-host","ipv6":true});
        }
        let mut imported = false;
        for profile in &mut self.profiles {
            profile.prepare(kernel)?;
            let active = Some(profile.id) == self.active;
            profile.install_providers(&mut config, target, active);
            if active {
                profile.install(&mut config, self.features.automatic, target)?;
                imported = profile.routing.has_rules();
            }
        }
        // Older versions accepted AutoProxy URLs here. Keep the preference
        // for migration without loading it as a DIRECT YAML rule provider.
        if !self.features.direct_domains.is_empty()
            && !gfwlist::is_official(&self.features.direct_domains)
        {
            let mut local = String::from("direct-domains");
            while !config["rule-providers"][&local].is_null() {
                local.push('-');
            }
            config["rule-providers"][&local] = json!({"type":"http","behavior":"domain",
                "format":"yaml","url":self.features.direct_domains,"interval":0,"proxy":"DIRECT"});
            config["rules"].as_array_mut().unwrap().insert(
                if imported { 0 } else { 3 },
                json!(format!("RULE-SET,{local},DIRECT")),
            );
        }
        let providers = self.gfw_list.install(&mut config);
        kernel
            .write(
                "PUT",
                "/configs?force=true",
                json!({"payload":config.to_string()}),
            )
            .map_err(|reason| {
                if imported {
                    "Unable to apply subscription rules. Check group references and the GEO database.".to_string()
                } else {
                    reason
                }
            })?;
        self.settings.verify(kernel)?;
        if !providers.is_empty() {
            let loaded = kernel.get("/providers/rules")?;
            for name in providers {
                if loaded["providers"][&name]["ruleCount"]
                    .as_u64()
                    .unwrap_or_default()
                    == 0
                {
                    return Err("Mihomo could not load the GFWList rules.".into());
                }
            }
        }
        if let Some(profile) = self.profiles.iter_mut().find(|p| Some(p.id) == self.active) {
            profile.resolve(kernel)?;
            profile.restore(kernel, self.features.automatic)?;
        } else {
            routing::choose(kernel, "GLOBAL", "PROXY")?;
        }
        self.snapshot(kernel)
    }

    fn snapshot(&self, kernel: &Kernel) -> Result<Value> {
        let mut profiles = Vec::new();
        let mut groups = json!([]);
        let mut selected = String::from("DIRECT");
        for profile in &self.profiles {
            let active = Some(profile.id) == self.active;
            if active {
                (groups, selected) = profile.groups_snapshot(kernel)?;
            }
            profiles.push(profile.snapshot(kernel, active)?);
        }
        Ok(
            json!({"version":kernel.version,"port":self.settings.mixed_port,"mode":kernel.get("/configs")?["mode"],
            "rules":kernel.get("/rules")?["rules"],"selected":selected,"groups":groups,
            "profiles":profiles,"active":self.active}),
        )
    }
}

pub struct Runtime {
    gfw_state: gfwlist::UpdateState,
    tun: Option<tun::Session>,
    kernel: Option<Kernel>,
    sources: Sources,
    guard: Option<recovery::Guard>,
    warning: Option<String>,
    reaped: usize,
    storage: Storage,
}

impl Runtime {
    pub fn open(dir: &Path) -> Result<Self> {
        let storage = Storage::open(dir)?;
        // Recover even when the subscriptions or the next kernel launch are broken.
        let recovered = recovery::recover(&storage);
        let mut sources = storage.load()?;
        sources
            .gfw_list
            .restore(&storage.home, &sources.features.direct_domains);
        storage.prune(&sources);
        Ok(Self {
            gfw_state: Default::default(),
            kernel: None,
            tun: None,
            sources,
            guard: None,
            reaped: recovered.as_ref().copied().unwrap_or_default(),
            warning: recovered.err(),
            storage,
        })
    }

    pub fn open_guarded(dir: &Path) -> Result<Self> {
        let mut runtime = Self::open(dir)?;
        runtime.guard = Some(recovery::Guard::spawn("--network-guard", dir.as_os_str())?);
        Ok(runtime)
    }

    fn recover(&mut self) -> Result<()> {
        let result = recovery::recover(&self.storage);
        self.warning = result.as_ref().err().cloned();
        self.reaped += result?;
        Ok(())
    }

    pub fn stop(&mut self) -> Result<()> {
        let tun = self.stop_tun();
        let proxy = Settings::disable(&self.storage.backup);
        let kernel = self.kernel.take().map_or(Ok(()), |mut k| k.stop());
        let result = recovery::combine([tun, proxy, kernel]);
        self.warning = result.as_ref().err().cloned();
        result
    }

    fn start(&mut self, binary: &Path) -> Result<Value> {
        if self.warning.is_some() || self.storage.backup.exists() || self.storage.tun.exists() {
            self.recover()?;
        }
        self.launch(binary, false)
    }

    fn launch(&mut self, binary: &Path, ws: bool) -> Result<Value> {
        let custom = self.custom_binary();
        let binary = if custom.is_file() {
            custom.as_path()
        } else {
            binary
        };
        let mut kernel = Kernel::launch(binary, self.sources.settings, &self.storage.home)?;
        kernel.monitor(ws, self.sources.settings.log_level);
        let state = self.sources.apply(&kernel)?;
        self.kernel = Some(kernel);
        Ok(state)
    }

    pub fn status(&self) -> Value {
        let mut status = json!({
            "running":self.kernel.is_some(),
            "recovery":{"warning":self.warning,"reaped":self.reaped,
                "pending":self.warning.is_some() || (self.tun.is_none() && self.storage.tun.exists())},
            "tun":self.tun_status(),
            "settings":self.sources.settings,
            "features":self.sources.features,
            "gfwList":self.gfw_status(),
            "ws":self.kernel.as_ref().is_some_and(|k| k.ws),
            "custom":self.custom_binary().is_file(),
            "systemProxy":self.storage.backup.exists(),
            "proxySupported":cfg!(any(windows, target_os = "macos")),
        });
        if self.kernel.is_none() {
            // A missing cache and an expired URL must not prevent editing/removal.
            status["active"] = json!(self.sources.active);
            status["profiles"] = self
                .sources
                .profiles
                .iter()
                .map(|p| json!({"id":p.id,"name":p.name,"url":p.url}))
                .collect();
        }
        status
    }

    // Also called by the native supervisor when the webview is suspended.
    pub fn check_health(&mut self) -> Result<()> {
        self.ensure_guard()?;
        self.check_tun()?;
        if let Some(kernel) = self.kernel.as_mut()
            && let Err(error) = kernel.alive()
        {
            self.kernel = None;
            self.stop()?;
            return Err(error);
        }
        Ok(())
    }

    fn ensure_guard(&mut self) -> Result<()> {
        if let Some(guard) = &mut self.guard
            && !guard.alive()
        {
            match recovery::Guard::spawn(
                "--network-guard",
                self.storage.home.parent().unwrap().as_os_str(),
            ) {
                Ok(replacement) => *guard = replacement,
                Err(error) => {
                    self.stop()?;
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    pub fn run(&mut self, binary: &Path, action: Action) -> Result<Value> {
        if let Action::Features { features } = &action
            && features.direct_domains != self.sources.features.direct_domains
            && gfwlist::is_official(&features.direct_domains)
        {
            return Err("Use the GFWList source instead of the direct domain list.".into());
        }
        if matches!(action, Action::Start | Action::Tun { enabled: true }) {
            self.ensure_guard()?;
        }
        match action {
            Action::Status => return Ok(self.status()),
            Action::RepairNetwork => {
                let stopped = self.stop();
                let recovered = self.recover();
                recovery::combine([stopped, recovered])
                    .inspect_err(|e| self.warning = Some(e.clone()))?;
                return Ok(json!({"status":self.status()}));
            }
            Action::Snapshot if self.kernel.is_none() => {
                return Ok(json!({"status":self.status()}));
            }
            Action::Tun { enabled } => return self.toggle_tun(enabled),
            Action::TunSettings { settings } => return self.save_tun(settings),
            Action::Restart | Action::Upgrade { .. } if self.tun.is_some() => self.stop_tun()?,
            Action::RestoreBundled => return self.restore_bundled(binary),
            Action::Features { features } if self.kernel.is_none() => {
                let mut next = self.sources.clone();
                next.features = features;
                next.validate()?;
                self.storage.save(&next)?;
                self.sources = next;
                return Ok(json!({"status":self.status()}));
            }
            Action::Settings { settings } if self.kernel.is_none() => {
                return self.update_settings(settings);
            }
            Action::Stop => {
                self.stop()?;
                return Ok(json!({"status":self.status()}));
            }
            Action::SystemProxy { enabled: false } => {
                Settings::disable(&self.storage.backup)?;
                return Ok(json!({"status":self.status()}));
            }
            Action::Start if self.kernel.is_none() => {
                let mut state = self.start(binary)?;
                state["status"] = self.status();
                return Ok(state);
            }
            Action::Configure { profiles, active } if self.kernel.is_none() => {
                // Allow removing an unavailable subscription while stopped.
                let next = self.sources.configured(profiles, active)?;
                if next.profiles.iter().any(|p| {
                    !self
                        .sources
                        .profiles
                        .iter()
                        .any(|old| old.id == p.id && old.url == p.url)
                }) {
                    return Err("Start Mihomo first".into());
                }
                self.storage.save(&next)?;
                self.sources = next;
                self.storage.prune(&self.sources);
                return Ok(json!({"status":self.status()}));
            }
            _ => {}
        }
        self.check_health()?;
        let kernel = self.kernel.as_mut().ok_or("Start Mihomo first")?;
        if matches!(action, Action::Poll) {
            let mut sample = kernel.poll()?;
            sample["proxyWarning"] = json!(Settings::check(&self.storage.backup).err());
            return Ok(sample);
        }
        let mut next = self.sources.clone();
        let result = match action {
            Action::Tun { .. }
            | Action::TunSettings { .. }
            | Action::Status
            | Action::RepairNetwork
            | Action::Stop
            | Action::Poll
            | Action::RestoreBundled => unreachable!(),
            Action::Restart => return self.restart(binary),
            Action::Upgrade { alpha, force } => return self.upgrade(binary, alpha, force),
            Action::DisconnectAll => {
                kernel.write("DELETE", "/connections", Value::Null)?;
                return Ok(Value::Null);
            }
            Action::Transport { ws } => {
                kernel.monitor(ws, self.sources.settings.log_level);
                return Ok(json!({"status":self.status()}));
            }
            Action::DisableRule { index, disabled } => {
                kernel.write(
                    "PATCH",
                    "/rules/disable",
                    json!({(index.to_string()):disabled}),
                )?;
                return self.sources.snapshot(kernel);
            }
            Action::Features { features } => {
                next.features = features;
                next.validate()?;
                next.apply(kernel)
            }
            Action::Settings { settings } => return self.update_settings(settings),
            Action::SystemProxy { .. } => {
                Settings::enable(&self.storage.backup, self.sources.settings.mixed_port)?;
                return Ok(json!({"status":self.status()}));
            }
            Action::Start | Action::Snapshot => {
                let mut state = self.sources.snapshot(kernel)?;
                state["status"] = self.status();
                return Ok(state);
            }
            Action::Mode { mode } => {
                next.mode = Some(mode);
                next.validate()?;
                kernel.write("PATCH", "/configs", json!({"mode":next.mode}))?;
                next.snapshot(kernel)
            }
            Action::TraySelect { id, .. } | Action::SelectGroup { id, .. }
                if next.active != Some(id) =>
            {
                return Err("The active subscription changed. Refresh and try again.".into());
            }
            Action::TraySelect { name, .. } if next.features.automatic => {
                let profile = next
                    .profiles
                    .iter_mut()
                    .find(|p| Some(p.id) == next.active)
                    .ok_or("Add a subscription first")?;
                profile.select_node(None, name.clone())?;
                next.features.automatic = false;
                if next.mode.as_deref() == Some("direct") {
                    next.mode = None;
                }
                next.apply(kernel).and_then(|state| {
                    if state["selected"] == name {
                        Ok(state)
                    } else {
                        Err("Nodes have changed. Select a node again.".into())
                    }
                })
            }
            select @ (Action::Select { .. }
            | Action::TraySelect { .. }
            | Action::SelectGroup { .. }) => {
                let profile = next
                    .profiles
                    .iter_mut()
                    .find(|p| Some(p.id) == next.active)
                    .ok_or("Add a subscription first")?;
                let choice =
                    match select {
                        Action::SelectGroup { group, member, .. }
                            if !next.features.automatic || group != profile.routing.primary() =>
                        {
                            profile.select_group(kernel, group, member)
                        }
                        Action::Select { name } | Action::TraySelect { name, .. }
                            if !next.features.automatic =>
                        {
                            profile.select_node(Some(kernel), name)
                        }
                        _ => return Err(
                            "Turn off automatic routing in Tools or pin a node in the AUTO group"
                                .into(),
                        ),
                    };
                choice.and_then(|_| {
                    if next.mode.as_deref() == Some("direct") {
                        next.mode = None;
                        kernel.write("PATCH", "/configs", json!({"mode":"rule"}))?;
                    }
                    next.snapshot(kernel)
                })
            }
            Action::Disconnect { ids } => {
                for id in ids {
                    let id = Uuid::parse_str(&id).map_err(|_| "Invalid connection ID")?;
                    kernel.write("DELETE", &format!("/connections/{id}"), Value::Null)?;
                }
                return Ok(Value::Null);
            }
            Action::Refresh { id } => {
                for p in next
                    .profiles
                    .iter_mut()
                    .filter(|p| id.is_none() || Some(p.id) == id)
                {
                    p.cache = Uuid::new_v4().to_string();
                }
                next.apply(kernel)
            }
            Action::Configure { profiles, active } => {
                next = self.sources.configured(profiles, active)?;
                next.apply(kernel)
            }
        };

        self.commit_sources(next, result)
    }

    fn commit_sources(&mut self, next: Sources, result: Result<Value>) -> Result<Value> {
        let kernel = self.kernel.as_ref().ok_or("Start Mihomo first")?;
        // Commit only validated kernel state. A failed disk write rolls the kernel
        // back as well, so the UI, next launch, and live routing stay consistent.
        let result = result.and_then(|state| {
            self.storage.save(&next)?;
            self.sources = next;
            Ok(state)
        });
        if result.is_err() && self.sources.apply(kernel).is_err() {
            self.stop()?;
            return Err(
                "Unable to restore the previous subscription. The core has stopped.".into(),
            );
        }
        self.storage.prune(&self.sources);
        result.map(|mut state| {
            state["status"] = self.status();
            state
        })
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if let Err(error) = self.stop() {
            eprintln!("Network cleanup incomplete. Kashton will retry at startup. {error}");
        }
    }
}

#[cfg(test)]
mod tests;
