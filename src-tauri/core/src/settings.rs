use crate::{
    Result, Runtime,
    process::Kernel,
    proxy::{Settings, SystemProxy},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::{TcpListener, TcpStream, UdpSocket};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Debug,
    Info,
    Warning,
    Error,
    Silent,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    pub mixed_port: u16,
    pub http_port: u16,
    pub socks_port: u16,
    pub ipv6: bool,
    pub log_level: LogLevel,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            mixed_port: 7890,
            http_port: 0,
            socks_port: 0,
            ipv6: true,
            log_level: LogLevel::Info,
        }
    }
}

impl Preferences {
    pub(super) fn ports(self) -> [u16; 3] {
        [self.mixed_port, self.http_port, self.socks_port]
    }

    pub fn validate(self) -> Result<()> {
        if self.mixed_port == 0 {
            return Err("The mixed port must be between 1 and 65535".into());
        }
        let ports = self.ports();
        for (index, port) in ports.iter().enumerate() {
            if *port != 0 && ports[..index].contains(port) {
                return Err("Enabled proxy ports must be unique".into());
            }
        }
        Ok(())
    }

    pub fn check_ports(self, current: Option<Self>) -> Result<()> {
        self.validate()?;
        for port in self.ports().into_iter().filter(|&port| port != 0) {
            let error = || {
                format!(
                    "Local proxy port {port} is in use or access was denied. Choose another port in Settings."
                )
            };
            if !current.is_some_and(|old| old.ports().contains(&port)) {
                TcpListener::bind(("127.0.0.1", port)).map_err(|_| error())?;
            }
            if port != self.http_port
                && !current.is_some_and(|old| old.mixed_port == port || old.socks_port == port)
            {
                UdpSocket::bind(("127.0.0.1", port)).map_err(|_| error())?;
            }
        }
        Ok(())
    }

    pub fn config(self) -> Value {
        json!({
            "mixed-port": self.mixed_port, "port": self.http_port, "socks-port": self.socks_port,
            "ipv6": self.ipv6, "log-level": self.log_level
        })
    }

    // A successful PATCH alone doesn't guarantee that all listeners bound.
    pub fn verify(self, kernel: &Kernel) -> Result<()> {
        let actual = kernel.get("/configs")?;
        for (key, expected) in self.config().as_object().unwrap() {
            if actual[key] != *expected {
                return Err(format!(
                    "Core setting {key} did not take effect. Check the ports or configuration."
                ));
            }
        }
        for port in self.ports().into_iter().filter(|&port| port != 0) {
            TcpStream::connect(("127.0.0.1", port))
                .map_err(|_| format!("Unable to connect to local proxy port {port}"))?;
        }
        Ok(())
    }

    fn apply(self, kernel: &Kernel, previous: Self) -> Result<()> {
        // Mihomo recreates listeners sequentially. Release reassigned ports first
        // so e.g. a direct swap of the HTTP and mixed ports can succeed.
        let target = self.config();
        let mut release = json!({});
        for (key, port) in ["mixed-port", "port", "socks-port"]
            .into_iter()
            .zip(previous.ports())
        {
            if port != 0 && self.ports().contains(&port) && target[key] != port {
                release[key] = json!(0);
            }
        }
        if release != json!({}) {
            kernel.write("PATCH", "/configs", release)?;
        }
        kernel.write("PATCH", "/configs", target)?;
        self.verify(kernel)
    }
}

impl Runtime {
    pub(super) fn update_settings(&mut self, settings: Preferences) -> Result<Value> {
        let old = self.sources.settings;
        if self.tun.is_some()
            && (old.mixed_port != settings.mixed_port || old.ipv6 != settings.ipv6)
        {
            return Err("Turn off TUN before changing the mixed port or IPv6 setting".into());
        }
        let mut next = self.sources.clone();
        next.settings = settings;
        if let Some(kernel) = &self.kernel {
            settings.check_ports(Some(old))?;
            let backup = &self.storage.backup;
            let retarget = old.mixed_port != settings.mixed_port
                && backup
                    .try_exists()
                    .map_err(|_| "Unable to check the system proxy backup")?;
            if retarget {
                Settings::check(backup)?;
            }
            let mut moved = false;
            let result = settings.apply(kernel, old).and_then(|_| {
                if retarget {
                    Settings::change_port(backup, old.mixed_port, settings.mixed_port)?;
                    moved = true;
                }
                self.storage.save(&next)
            });
            if let Err(error) = result {
                if old.apply(kernel, settings).is_err() {
                    self.stop()?;
                    return Err("Unable to restore settings. The core has stopped. Check ports and try again.".into());
                }
                if moved
                    && Settings::change_port(backup, settings.mixed_port, old.mixed_port).is_err()
                {
                    Settings::disable(backup)?;
                    return Err("Settings were not saved. Previous ports restored and system proxy disabled.".into());
                }
                return Err(error);
            }
        } else {
            settings.check_ports(None)?;
            self.storage.save(&next)?;
        }
        if old.log_level != settings.log_level
            && let Some(kernel) = &mut self.kernel
        {
            kernel.monitor(kernel.ws, settings.log_level);
        }
        self.sources = next;
        Ok(json!({"status":self.status()}))
    }
}
