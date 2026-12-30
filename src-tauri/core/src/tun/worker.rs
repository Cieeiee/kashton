use super::{Setup, platform, read_line};
use crate::{Kernel, Result};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Read, Write},
    net::TcpStream,
    path::Path,
    time::Duration,
};
use uuid::Uuid;

impl Setup {
    pub(super) fn config(&self) -> Result<Value> {
        self.settings.validate()?;
        if self.port == 0 {
            return Err("Invalid mixed port".into());
        }
        let s = &self.settings;
        let device = if cfg!(windows) && s.device.is_empty() {
            "MihomoDesktop"
        } else {
            &s.device
        };
        let mut tun = json!({
            "enable":false,"device":device,"stack":s.stack,"mtu":s.mtu,
            "auto-route":s.auto_route,"auto-detect-interface":true,"strict-route":s.strict_route,
            "dns-mode":"disabled","dns-hijack":[],
        });
        if s.auto_route && s.bypass_lan {
            let mut excluded = vec!["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"];
            if self.ipv6 {
                excluded.push("fc00::/7");
            }
            tun["route-exclude-address"] = json!(excluded);
        }
        // This instance only owns the adapter. All policy, subscriptions and
        // node credentials stay in the ordinary, non-elevated kernel.
        let mut config = json!({
            "mode":"rule","log-level":"warning","allow-lan":false,"ipv6":self.ipv6,
            "profile":{"store-selected":false,"store-fake-ip":false},
            "proxies":[{"name":"Desktop","type":"socks5","server":"127.0.0.1","port":self.port,"udp":true}],
            "rules":["MATCH,Desktop"],
            "tun":tun
        });
        if s.dns_hijack {
            config["dns"] = json!({"enable":true,"enhanced-mode":"redir-host","ipv6":self.ipv6,"nameserver":[s.dns_server]});
            config["tun"]["dns-hijack"] = json!(["any:53", "tcp://any:53"]);
            if cfg!(windows) && s.auto_route {
                config["tun"]["dns-mode"] = json!(if s.strict_route { "hijack" } else { "native" });
            }
        }
        Ok(config)
    }
}

struct Gateway {
    kernel: Kernel,
    closed: bool,
}

impl Gateway {
    fn enable(&mut self) -> Result<String> {
        self.kernel
            .write("PATCH", "/configs", json!({"tun":{"enable":true}}))
            .map_err(|_| "Virtual adapter initialization failed or timed out. Check drivers and permissions.")?;
        // Mihomo may return HTTP 204 even when the driver failed to start.
        let cfg = self.kernel.get("/configs")?;
        let device = cfg["tun"]["device"].as_str().unwrap_or_default();
        if cfg["tun"]["enable"] != true || device.is_empty() || !platform::exists(device) {
            return Err(
                "Unable to create the TUN adapter. Check permissions, device name and drivers."
                    .into(),
            );
        }
        Ok(device.to_string())
    }

    fn disable(&mut self) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        self.kernel
            .write("PATCH", "/configs", json!({"tun":{"enable":false}}))?;
        if self.kernel.get("/configs")?["tun"]["enable"] != false {
            return Err("The core did not turn off TUN".into());
        }
        self.closed = true;
        Ok(())
    }
}

impl Drop for Gateway {
    fn drop(&mut self) {
        let _ = self.disable();
    }
}

fn launch(
    link: &TcpStream,
    setup: Setup,
    home: &Path,
    mut image: impl Read,
) -> Result<(Gateway, String)> {
    let config = setup.config()?;
    let device = config["tun"]["device"].as_str().unwrap_or_default();
    // In particular, never attach to an existing Windows Wintun adapter.
    if !device.is_empty() && platform::exists(device) {
        return Err("Virtual adapter name already in use. Choose another name.".into());
    }
    let binary = home.join(if cfg!(windows) {
        "mihomo.exe"
    } else {
        "mihomo"
    });
    let mut file = File::create_new(&binary).map_err(|_| "Unable to write the TUN core")?;
    io::copy(&mut image, &mut file).map_err(|_| "Unable to unpack the TUN core")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o700))
            .map_err(|_| "Unable to set TUN core permissions")?;
    }
    drop(file);
    let mut gateway = Gateway {
        kernel: Kernel::launch_gateway(&binary, home, config)?,
        closed: false,
    };
    // Unpacking and booting the private kernel may take several seconds.
    // A desktop that disappeared during setup no longer wants an adapter.
    link.set_nonblocking(true)
        .map_err(|_| "Unable to check the TUN session")?;
    let connected = matches!(link.peek(&mut [0]), Err(e) if e.kind() == io::ErrorKind::WouldBlock);
    link.set_nonblocking(false)
        .map_err(|_| "Unable to restore the TUN channel")?;
    if !connected {
        return Err("Desktop session disconnected".into());
    }
    let device = gateway.enable()?;
    Ok((gateway, device))
}

// Entry point for --tun-worker. The executable and paths never come from IPC.
// The one-shot control connection accepts only typed setup followed by EOF.
pub fn tun_worker(image: impl Read) -> Result<()> {
    if !platform::elevated() {
        return Err("Administrator access required".into());
    }
    let mut args = std::env::args().skip(2);
    let port = args
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("Invalid port")?;
    let ticket = args
        .next()
        .and_then(|s| Uuid::parse_str(&s).ok())
        .ok_or("Invalid session")?;
    let mut link =
        TcpStream::connect(("127.0.0.1", port)).map_err(|_| "Unable to connect to Kashton")?;
    link.set_read_timeout(Some(Duration::from_secs(8)))
        .map_err(|_| "Unable to set the timeout")?;
    link.write_all(ticket.as_bytes())
        .map_err(|_| "Authorization session expired")?;
    let setup = serde_json::from_slice(&read_line(&link)?).map_err(|_| "Invalid TUN parameters")?;
    let mut builder = tempfile::Builder::new();
    builder.prefix("MihomoTun-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let dir = builder
        .tempdir_in(platform::private_root()?)
        .map_err(|_| "Unable to create a private adapter working directory")?;
    let result = launch(&link, setup, dir.path(), image);
    let reply = result.as_ref().map(|(_, name)| name);
    writeln!(link, "{}", json!(reply)).map_err(|_| "TUN session ended")?;
    let (mut gateway, _) = result?;
    link.set_read_timeout(Some(Duration::from_secs(1)))
        .map_err(|_| "Unable to monitor the authorization session")?;
    loop {
        match link.read(&mut [0u8; 1]) {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                gateway.kernel.alive()?
            }
            _ => break,
        }
    }
    let disabled = gateway.disable().or_else(|_| gateway.disable());
    let exited = gateway.kernel.stop();
    drop(gateway);
    let removed = dir.close();
    let stopped = disabled.is_ok() && exited.is_ok() && removed.is_ok();
    let _ = link.write_all(&[u8::from(stopped)]);
    Ok(())
}
