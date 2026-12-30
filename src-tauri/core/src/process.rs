use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

use crate::{Preferences, Result};

pub struct Kernel {
    child: Child,
    #[cfg(windows)]
    job: Option<std::os::windows::io::OwnedHandle>,
    #[cfg(target_os = "macos")]
    guard: Option<crate::recovery::Guard>,
    pub(crate) home: PathBuf,
    controller: String,
    secret: String,
    agent: ureq::Agent,
    streams: crate::streams::Streams,
    pub ws: bool,
    pub(crate) outbound: String,
    pub version: String,
}

impl Drop for Kernel {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

impl Kernel {
    pub(crate) fn stop(&mut self) -> Result<()> {
        #[cfg(windows)]
        drop(self.job.take());
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            return Ok(());
        }
        if self.child.kill().is_err() && !matches!(self.child.try_wait(), Ok(Some(_))) {
            return Err("Unable to stop the managed core process".into());
        }
        self.child
            .wait()
            .map(|_| ())
            .map_err(|_| "Unable to confirm core shutdown".into())
    }

    pub fn launch(binary: &Path, settings: Preferences, home: &Path) -> Result<Self> {
        settings.check_ports(None)?;
        // Mihomo auto-downloads a panel if the UI directory is empty.
        let ui = home.join("ui");
        std::fs::create_dir_all(&ui)
            .and_then(|_| {
                if std::fs::read_dir(&ui)?.next().is_none() {
                    std::fs::File::create_new(ui.join(".local"))?;
                }
                Ok(())
            })
            .map_err(|_| "Unable to prepare the dashboard directory")?;
        Self::spawn(
            binary,
            home,
            &settings.ports(),
            Some(settings.mixed_port),
            |kernel| {
                // Block forwarding until the saved sources have been restored.
                let mut config = kernel.config("rule", settings);
                config["rules"] = json!(["MATCH,REJECT"]);
                config
            },
        )
    }

    pub(crate) fn launch_gateway(binary: &Path, home: &Path, mut config: Value) -> Result<Self> {
        Self::spawn(binary, home, &[], None, |kernel| {
            config["external-controller"] = json!(kernel.controller);
            config["secret"] = json!(kernel.secret);
            config
        })
    }

    fn spawn(
        binary: &Path,
        home: &Path,
        ports: &[u16],
        listener: Option<u16>,
        config: impl FnOnce(&Self) -> Value,
    ) -> Result<Self> {
        let (api, controller) = loop {
            let api = TcpListener::bind(("127.0.0.1", 0))
                .map_err(|_| "Unable to allocate a controller port")?;
            let addr = api
                .local_addr()
                .map_err(|_| "Unable to read the controller port")?;
            if !ports.contains(&addr.port()) {
                break (api, addr.to_string());
            }
        };
        let mut command = Command::new(binary);
        if listener.is_none() {
            // The privileged gateway has a private working directory. Never
            // inherit paths, proxy settings or Mihomo overrides from the UI.
            command
                .current_dir(home)
                .env_clear()
                .env("HOME", home)
                .env("TMPDIR", home);
            #[cfg(unix)]
            command.env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
            #[cfg(windows)]
            {
                let root = crate::tun::windows::system_root()?;
                command
                    .env("PATH", root.join("System32"))
                    .env("SystemRoot", &root)
                    .env("WINDIR", &root)
                    .env("TEMP", home)
                    .env("TMP", home);
            }
        }
        for (key, _) in std::env::vars_os() {
            if key
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("CLASH_")
            {
                command.env_remove(key);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        drop(api);
        let child = command
            .arg("-d")
            .arg(home)
            .args(["-f", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(
                |_| "Unable to start Mihomo. Check the bundled binary and its execute permissions.",
            )?;
        let mut kernel = Self {
            child,
            #[cfg(windows)]
            job: None,
            #[cfg(target_os = "macos")]
            guard: None,
            home: home.to_owned(),
            controller,
            secret: Uuid::new_v4().to_string(),
            streams: Default::default(),
            ws: false,
            outbound: String::new(),
            version: String::new(),
            agent: ureq::AgentBuilder::new()
                .try_proxy_from_env(false)
                .redirects(0)
                .timeout(Duration::from_secs(2))
                .build(),
        };
        #[cfg(windows)]
        {
            kernel.job = Some(crate::recovery::contain(&kernel.child)?);
        }
        #[cfg(target_os = "macos")]
        if !cfg!(test) {
            kernel.guard = Some(crate::recovery::contain(&kernel.child)?);
        }
        let config = config(&kernel);
        kernel
            .child
            .stdin
            .take()
            .unwrap()
            .write_all(config.to_string().as_bytes())
            .map_err(|_| "Unable to write the core configuration")?;
        let until = Instant::now() + Duration::from_secs(6);
        while Instant::now() < until {
            kernel.alive()?;
            if let Ok(info) = kernel.get("/version")
                && info["meta"] == true
                && listener.is_none_or(|port| TcpStream::connect(("127.0.0.1", port)).is_ok())
            {
                kernel.version = info["version"].as_str().unwrap_or_default().to_owned();
                return Ok(kernel);
            }
            thread::sleep(Duration::from_millis(80));
        }
        Err("Mihomo startup timed out. Check local ports and the core version.".into())
    }

    pub fn config(&self, mode: &str, settings: Preferences) -> Value {
        let mut config = json!({
            "external-ui":"ui","external-controller": self.controller, "secret": self.secret,
            "allow-lan": false, "bind-address":"127.0.0.1",
            "mode":mode,"interface-name":self.outbound,"tun":{"enable":false},
            "profile":{"store-selected":false},
            "proxy-groups":[{"name":"PROXY","type":"select","proxies":["DIRECT"]}],
            "rules":["DOMAIN,localhost,DIRECT","IP-CIDR,127.0.0.0/8,DIRECT,no-resolve",
                "IP-CIDR,192.168.0.0/16,DIRECT,no-resolve","MATCH,PROXY"]
        });
        config
            .as_object_mut()
            .unwrap()
            .append(settings.config().as_object_mut().unwrap());
        config
    }

    pub fn wait_for_exit(&mut self) {
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until && self.alive().is_ok() {
            thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn alive(&mut self) -> Result<()> {
        #[cfg(target_os = "macos")]
        if self.guard.as_mut().is_some_and(|g| !g.alive()) {
            return Err("Core watchdog disconnected".into());
        }
        match self.child.try_wait() {
            Ok(None) => Ok(()),
            _ => Err("Mihomo exited unexpectedly. Restart the core.".into()),
        }
    }

    pub fn get(&self, path: &str) -> Result<Value> {
        let response = self
            .request("GET", path)
            .call()
            .map_err(|_| "Unable to read Mihomo status")?;
        serde_json::from_reader(response.into_reader().take(32 << 20))
            .map_err(|_| "Invalid core response".into())
    }

    pub(crate) fn request(&self, method: &str, path: &str) -> ureq::Request {
        self.agent
            .request(method, &format!("http://{}{path}", self.controller))
            .set("Authorization", &format!("Bearer {}", self.secret))
    }

    pub fn write(&self, method: &str, path: &str, body: Value) -> Result<()> {
        let response = self
            .request(method, path)
            .timeout(Duration::from_secs(if body["tun"]["enable"] == true {
                // First-time Wintun driver setup may exceed a normal API timeout.
                15
            } else if path.starts_with("/configs?") || path.starts_with("/providers/") {
                30
            } else {
                2
            }))
            .set("Content-Type", "application/json")
            .send_string(&body.to_string())
            .map_err(|_| "Core operation failed. Check the node or subscription.")?;
        if !(200..300).contains(&response.status()) {
            return Err("The core rejected the request".into());
        }
        Ok(())
    }

    pub fn monitor(&mut self, ws: bool, level: crate::LogLevel) {
        self.ws = ws;
        self.streams = crate::streams::Streams::start(&self.controller, &self.secret, ws, level);
    }

    pub fn poll(&self) -> Result<Value> {
        self.streams.poll(self)
    }
}
