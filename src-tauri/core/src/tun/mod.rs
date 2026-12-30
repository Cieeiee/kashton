use crate::{
    Kernel, Result, Runtime, Storage,
    proxy::{Settings, SystemProxy},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::Read,
    net::{Shutdown, TcpStream},
    time::Duration,
};
#[cfg(any(windows, target_os = "macos"))]
use std::{io::Write, net::TcpListener, thread, time::Instant};
#[cfg(any(windows, target_os = "macos"))]
use uuid::Uuid;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
pub(crate) mod windows;
#[cfg(windows)]
use windows as platform;
#[cfg(any(windows, target_os = "macos"))]
mod restore;
#[cfg(any(windows, target_os = "macos"))]
mod worker;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) use restore::restore;
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn restore(_: &Storage) -> Result<()> {
    Ok(())
}
#[cfg(any(windows, target_os = "macos"))]
pub use worker::tun_worker;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stack {
    Mixed,
    System,
    Gvisor,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct TunSettings {
    device: String,
    stack: Stack,
    mtu: u16,
    auto_route: bool,
    strict_route: bool,
    bypass_lan: bool,
    dns_hijack: bool,
    dns_server: String,
    outbound: String,
}

impl Default for TunSettings {
    fn default() -> Self {
        Self {
            device: String::new(),
            stack: Stack::Mixed,
            mtu: 1500,
            auto_route: true,
            strict_route: false,
            bypass_lan: true,
            dns_hijack: false,
            dns_server: "1.1.1.1".into(),
            outbound: String::new(),
        }
    }
}

impl TunSettings {
    pub(crate) fn validate(&self) -> Result<()> {
        if !(1280..=9000).contains(&self.mtu) {
            return Err("TUN MTU must be an integer between 1280 and 9000".into());
        }
        if !self.auto_route && self.strict_route {
            return Err("Strict routing requires auto route".into());
        }
        if self.device.trim() != self.device
            || self.device.len() > 32
            || self
                .device
                .chars()
                .any(|c| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        {
            return Err(
                "Use up to 32 letters, numbers, hyphens or underscores for the device name".into(),
            );
        }
        if cfg!(target_os = "macos")
            && !self.device.is_empty()
            && !self
                .device
                .strip_prefix("utun")
                .is_some_and(|s| s.parse::<i16>().is_ok_and(|v| v >= 0 && v.to_string() == s))
        {
            return Err("On macOS, use utun followed by a number, such as utun9".into());
        }
        if !self.device.is_empty() && self.device == self.outbound {
            return Err(
                "The outbound interface and virtual adapter must have different names".into(),
            );
        }
        if self.outbound.trim() != self.outbound
            || self.outbound.chars().any(char::is_control)
            || self.outbound.len() > 256
        {
            return Err("Invalid outbound interface name".into());
        }
        if self.dns_hijack
            && !self
                .dns_server
                .parse::<std::net::Ipv4Addr>()
                .is_ok_and(|ip| {
                    !ip.is_unspecified()
                        && !ip.is_loopback()
                        && !ip.is_multicast()
                        && !ip.is_broadcast()
                })
        {
            return Err("Enter a valid non-loopback IPv4 DNS server address".into());
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Setup {
    settings: TunSettings,
    port: u16,
    ipv6: bool,
}

pub(super) struct Session {
    link: TcpStream,
    device: String,
    outbound: String,
    original: String,
    #[cfg(any(windows, target_os = "macos"))]
    _authorization: Option<platform::Authorization>,
}

impl Session {
    fn alive(&self) -> bool {
        matches!(self.link.peek(&mut [0]),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock)
    }

    fn close(self) -> Result<()> {
        let link = self.link;
        let stop = || -> std::io::Result<()> {
            link.set_nonblocking(false)?;
            link.set_read_timeout(Some(Duration::from_secs(12)))?;
            link.shutdown(Shutdown::Write)?;
            let mut ack = [0u8; 1];
            (&link).read_exact(&mut ack)?;
            if ack[0] != 1 {
                return Err(std::io::Error::other("shutdown"));
            }
            Ok(())
        };
        stop().map_err(|_| {
            "TUN shutdown was not confirmed. Check network adapters and routes.".to_owned()
        })
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn connect() -> Result<(TcpStream, platform::Authorization)> {
    let server = TcpListener::bind("127.0.0.1:0")
        .map_err(|_| "Unable to allocate a port for the TUN helper")?;
    let port = server
        .local_addr()
        .map_err(|_| "Unable to read the local port")?
        .port();
    server
        .set_nonblocking(true)
        .map_err(|_| "Unable to initialize the TUN channel")?;
    let ticket = Uuid::new_v4();
    let mut authorization = platform::authorize(port, ticket)?;
    let deadline = Instant::now() + Duration::from_secs(90);
    while Instant::now() < deadline {
        authorization.check()?;
        if let Ok((mut link, _)) = server.accept() {
            let mut hello = [0u8; 16];
            let _ = link.set_read_timeout(Some(Duration::from_millis(800)));
            if link.read_exact(&mut hello).is_ok() && hello == *ticket.as_bytes() {
                link.set_read_timeout(Some(Duration::from_secs(25)))
                    .map_err(|_| "TUN channel initialization failed")?;
                return Ok((link, authorization));
            }
        }
        thread::sleep(Duration::from_millis(60));
    }
    Err("Administrator authorization timed out. Enable TUN again.".into())
}

#[cfg(any(windows, target_os = "macos"))]
fn start(mut setup: Setup, kernel: &mut Kernel, storage: &Storage) -> Result<Session> {
    setup.settings.validate()?;
    let (mut link, authorization) = connect()?;
    let outbound = if setup.settings.outbound.is_empty() {
        platform::outbound()?
    } else {
        setup.settings.outbound.clone()
    };
    if !platform::exists(&outbound) || outbound == setup.settings.device {
        return Err("Outbound interface unavailable. Check the interface name.".into());
    }
    // Bind the ordinary kernel before the gateway installs its default routes.
    // This prevents proxied traffic from re-entering the virtual adapter.
    let mut journal =
        restore::Journal::prepare(&mut setup.settings, &kernel.outbound, &storage.tun)?;
    kernel.bind_outbound(&outbound)?;
    let mut data =
        serde_json::to_vec(&setup).map_err(|_| "Unable to generate the TUN configuration")?;
    data.push(b'\n');
    link.write_all(&data)
        .map_err(|_| "Unable to send the TUN configuration")?;
    let reply = read_line(&link)?;
    let device = serde_json::from_slice::<Result<String>>(&reply)
        .map_err(|_| "Invalid response from the TUN helper")??;
    if device.is_empty() || !platform::exists(&device) {
        return Err("TUN adapter not found. Check drivers and permissions.".into());
    }
    journal.activated(device.clone(), &storage.tun)?;
    link.set_nonblocking(true)
        .map_err(|_| "Unable to monitor the TUN helper")?;
    Ok(Session {
        device,
        outbound,
        original: journal.outbound_before,
        _authorization: Some(authorization),
        link,
    })
}

#[cfg(any(windows, target_os = "macos"))]
fn read_line(link: &TcpStream) -> Result<Vec<u8>> {
    use std::io::{BufRead, BufReader};
    let mut bytes = Vec::new();
    BufReader::new(link.take(4096))
        .read_until(b'\n', &mut bytes)
        .map_err(|_| "TUN helper communication timed out")?;
    if bytes.last() != Some(&b'\n') {
        return Err("TUN helper disconnected. Check administrator permissions and drivers.".into());
    }
    Ok(bytes)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn start(_: Setup, _: &mut Kernel, _: &Storage) -> Result<Session> {
    Err("TUN is unavailable on this platform".into())
}

impl Kernel {
    fn bind_outbound(&mut self, name: &str) -> Result<()> {
        // A lost HTTP response can still leave the patch applied. Remember
        // the requested binding first so rollback always attempts to clear it.
        self.outbound = name.to_owned();
        self.write("PATCH", "/configs", json!({"interface-name":name}))?;
        let current = self.get("/configs")?;
        if current["interface-name"].as_str().unwrap_or_default() != name {
            return Err("Unable to bind the outbound interface".into());
        }
        Ok(())
    }
}

impl Runtime {
    pub(super) fn tun_status(&self) -> Value {
        #[cfg(any(windows, target_os = "macos"))]
        let elevated = platform::elevated();
        #[cfg(not(any(windows, target_os = "macos")))]
        let elevated = false;
        json!({
            "supported":cfg!(any(windows,target_os="macos")),
            "platform":std::env::consts::OS,
            "elevated":elevated,
            "enabled":self.tun.is_some(),
            "device":self.tun.as_ref().map(|t|&t.device),
            "outbound":self.tun.as_ref().map(|t|&t.outbound),
            "settings":self.sources.tun,
        })
    }

    pub(super) fn save_tun(&mut self, settings: TunSettings) -> Result<Value> {
        if self.tun.is_some() {
            return Err("Turn off TUN before changing virtual adapter settings".into());
        }
        settings.validate()?;
        let mut next = self.sources.clone();
        next.tun = settings;
        self.storage.save(&next)?;
        self.sources = next;
        Ok(json!({"status":self.status()}))
    }

    pub(super) fn toggle_tun(&mut self, enabled: bool) -> Result<Value> {
        if !enabled {
            self.stop_tun()?;
        } else if self.tun.is_none() {
            if self
                .storage
                .tun
                .try_exists()
                .map_err(|_| "Unable to check the recovery record")?
                || self.warning.is_some()
            {
                return Err(
                    "Network recovery is pending. Run Network repair in Settings first.".into(),
                );
            }
            let kernel = self.kernel.as_mut().ok_or("Start Mihomo first")?;
            kernel.alive()?;
            let prefs = self.sources.settings;
            let setup = Setup {
                settings: self.sources.tun.clone(),
                port: prefs.mixed_port,
                ipv6: prefs.ipv6,
            };
            match start(setup, kernel, &self.storage) {
                Ok(session) => self.tun = Some(session),
                Err(error) => {
                    self.stop_tun()?;
                    return Err(error);
                }
            }
        }
        Ok(json!({"status":self.status()}))
    }

    pub(super) fn stop_tun(&mut self) -> Result<()> {
        let original = self
            .tun
            .as_ref()
            .map(|s| s.original.clone())
            .unwrap_or_default();
        let closed = self.tun.take().map_or(Ok(()), Session::close);
        let mut binding = Ok(());
        if let Some(kernel) = &mut self.kernel
            && kernel.outbound != original
            && kernel.bind_outbound(&original).is_err()
        {
            self.kernel = None;
            binding = crate::recovery::combine([
                Err(
                    "Unable to restore the default outbound interface. The core has stopped."
                        .into(),
                ),
                Settings::disable(&self.storage.backup),
            ]);
        }
        let network = closed.and_then(|_| restore(&self.storage));
        let result = crate::recovery::combine([network, binding]);
        if let Err(e) = &result {
            self.warning = Some(e.clone());
        }
        result
    }

    pub(super) fn check_tun(&mut self) -> Result<()> {
        if let Some(session) = &self.tun {
            let ok = session.alive();
            #[cfg(any(windows, target_os = "macos"))]
            let ok = ok && platform::exists(&session.device) && platform::exists(&session.outbound);
            if !ok {
                self.stop_tun()?;
                return Err(
                    "TUN helper or adapter disconnected. Check your network and enable TUN again."
                        .into(),
                );
            }
        }
        Ok(())
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests;
