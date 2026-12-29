mod process;

use process::Kernel;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use uuid::Uuid;

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Deserialize)]
pub struct Profile {
    id: u32,
    name: String,
    url: String,
    #[serde(skip)]
    cache: String,
    #[serde(skip)]
    selected: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Action {
    Start,
    Stop,
    Poll,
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
    Disconnect {
        ids: Vec<String>,
    },
}

#[derive(Default, Clone)]
struct Sources {
    profiles: Vec<Profile>,
    active: Option<u32>,
}

impl Sources {
    fn apply(&self, kernel: &Kernel, mode: &str) -> Result<()> {
        let mut config = kernel.config(mode);
        for profile in &self.profiles {
            let key = format!("sub-{}", profile.id);
            config["proxy-providers"][&key] = json!({
                "type":"http","url":profile.url,"interval":0,"proxy":"DIRECT",
                "path":format!("./{}.yaml",profile.cache)
            });
            if Some(profile.id) == self.active {
                config["proxy-groups"][0] = json!({"name":"PROXY","type":"select","use":[key]});
            }
        }
        kernel.write(
            "PUT",
            "/configs?force=true",
            json!({"payload":config.to_string()}),
        )?;
        kernel.write("PUT", "/proxies/GLOBAL", json!({"name":"PROXY"}))?;
        if let Some(name) = self
            .profiles
            .iter()
            .find(|p| Some(p.id) == self.active)
            .and_then(|p| p.selected.as_ref())
        {
            let group = kernel.get("/proxies/PROXY")?;
            if group["all"]
                .as_array()
                .is_some_and(|list| list.iter().any(|node| node == name))
            {
                kernel.write("PUT", "/proxies/PROXY", json!({"name":name}))?;
            }
        }
        Ok(())
    }

    fn snapshot(&self, kernel: &Kernel) -> Result<Value> {
        let mut profiles = Vec::new();
        for profile in &self.profiles {
            let source = kernel.get(&format!("/providers/proxies/sub-{}", profile.id))?;
            let nodes = source["proxies"]
                .as_array()
                .filter(|v| !v.is_empty())
                .ok_or("订阅未返回可用节点，请检查链接或订阅格式")?;
            let nodes: Vec<_> = nodes
                .iter()
                .map(|node| {
                    let delay = node["history"]
                        .as_array()
                        .and_then(|v| v.last())
                        .map(|v| &v["delay"]);
                    json!({"name":node["name"],"protocol":node["type"],"latency":delay})
                })
                .collect();
            profiles.push(
                json!({"id":profile.id,"name":profile.name,"url":profile.url,
                "updatedAt":source["updatedAt"],"nodes":nodes,"usage":source["subscriptionInfo"]}),
            );
        }
        Ok(
            json!({"version":kernel.version,"port":kernel.port,"mode":kernel.get("/configs")?["mode"],
            "rules":kernel.get("/rules")?["rules"],"selected":kernel.get("/proxies/PROXY")?["now"],
            "profiles":profiles,"active":self.active}),
        )
    }
}

#[derive(Default)]
pub struct Runtime {
    kernel: Option<Kernel>,
    sources: Sources,
    home: Option<tempfile::TempDir>,
    mode: Option<String>,
}

impl Runtime {
    pub fn stop(&mut self) {
        self.kernel = None;
    }

    fn start(&mut self, binary: &Path, port: u16) -> Result<Value> {
        // Keep provider files across stop/start, but only for this application session.
        if self.home.is_none() {
            let mut builder = tempfile::Builder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                builder.permissions(std::fs::Permissions::from_mode(0o700));
            }
            self.home = Some(
                builder
                    .prefix("mihomo-desktop-")
                    .tempdir()
                    .map_err(|_| "无法创建内核工作目录")?,
            );
        }
        let kernel = Kernel::launch(binary, port, self.home.as_ref().unwrap().path())?;
        self.sources
            .apply(&kernel, self.mode.as_deref().unwrap_or("rule"))?;
        let state = self.sources.snapshot(&kernel)?;
        self.kernel = Some(kernel);
        Ok(state)
    }

    pub fn run(&mut self, binary: &Path, action: Action) -> Result<Value> {
        if matches!(action, Action::Stop) {
            self.stop();
            return Ok(Value::Null);
        }
        if matches!(action, Action::Start) && self.kernel.is_none() {
            return self.start(binary, 7890);
        }
        let kernel = self.kernel.as_mut().ok_or("请先启动 Mihomo")?;
        if let Err(error) = kernel.alive() {
            self.stop();
            return Err(error);
        }
        match action {
            Action::Start => (),
            Action::Stop => unreachable!(),
            Action::Poll => return kernel.poll(),
            Action::Mode { mode } => {
                if !matches!(mode.as_str(), "rule" | "global" | "direct") {
                    return Err("未知的代理模式".into());
                }
                kernel.write("PATCH", "/configs", json!({"mode":mode}))?;
                self.mode = Some(mode);
            }
            Action::Select { name } => {
                kernel.write("PUT", "/proxies/PROXY", json!({"name":name}))?;
                if let Some(profile) = self
                    .sources
                    .profiles
                    .iter_mut()
                    .find(|p| Some(p.id) == self.sources.active)
                {
                    profile.selected = Some(name);
                }
                if kernel.get("/configs")?["mode"] == "direct" {
                    kernel.write("PATCH", "/configs", json!({"mode":"rule"}))?;
                    self.mode = None;
                }
            }
            Action::Disconnect { ids } => {
                for id in ids {
                    let id = Uuid::parse_str(&id).map_err(|_| "无效的连接编号")?;
                    kernel.write("DELETE", &format!("/connections/{id}"), Value::Null)?;
                }
                return Ok(Value::Null);
            }
            Action::Refresh { id } => {
                for profile in &self.sources.profiles {
                    if id.is_none() || Some(profile.id) == id {
                        kernel.write(
                            "PUT",
                            &format!("/providers/proxies/sub-{}", profile.id),
                            Value::Null,
                        )?;
                    }
                }
            }
            Action::Configure {
                mut profiles,
                active,
            } => {
                if !profiles.is_empty() && !profiles.iter().any(|p| Some(p.id) == active) {
                    return Err("请选择有效的订阅".into());
                }
                let mut ids = std::collections::HashSet::new();
                for profile in &mut profiles {
                    if !ids.insert(profile.id)
                        || !(profile.url.starts_with("https://")
                            || profile.url.starts_with("http://"))
                    {
                        return Err("订阅编号或地址无效".into());
                    }
                    if let Some(old) = self
                        .sources
                        .profiles
                        .iter()
                        .find(|old| old.url == profile.url)
                    {
                        profile.cache = old.cache.clone();
                        profile.selected = old.selected.clone();
                    } else {
                        profile.cache = Uuid::new_v4().to_string();
                    }
                }
                let next = Sources { profiles, active };
                let mode = self.mode.as_deref().unwrap_or("rule");
                let result = next.apply(kernel, mode).and_then(|_| next.snapshot(kernel));
                if result.is_ok() {
                    self.sources = next;
                } else if self
                    .sources
                    .apply(kernel, mode)
                    .and_then(|_| self.sources.snapshot(kernel))
                    .is_err()
                {
                    self.stop();
                    return Err("恢复原订阅失败，已停止内核".into());
                }
                return result;
            }
        }
        self.sources.snapshot(kernel)
    }
}

#[cfg(test)]
mod tests;
