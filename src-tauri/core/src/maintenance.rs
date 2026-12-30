use crate::{Kernel, Preferences, Result, Runtime, Settings, SystemProxy};
use serde_json::{Value, json};
use std::{
    fs,
    net::TcpListener,
    path::{Path, PathBuf},
    time::Duration,
};

impl Runtime {
    pub(super) fn custom_binary(&self) -> PathBuf {
        self.storage.home.with_file_name(if cfg!(windows) {
            "mihomo.exe"
        } else {
            "mihomo"
        })
    }

    fn relaunch(&mut self, binary: &Path) -> Result<Value> {
        let ws = self.kernel.take().is_some_and(|k| k.ws);
        match self.launch(binary, ws) {
            Ok(mut state) => {
                state["status"] = self.status();
                Ok(state)
            }
            Err(e) => {
                Settings::disable(&self.storage.backup)?;
                Err(e)
            }
        }
    }

    pub(super) fn restart(&mut self, binary: &Path) -> Result<Value> {
        // Restart re-execs with -f - and an exhausted stdin. Do not let a
        // replacement process load an unmanaged default config on Windows.
        if self
            .storage
            .home
            .join("config.yaml")
            .try_exists()
            .map_err(|_| "Unable to check the core directory")?
        {
            return Err("The core directory contains an extra config.yaml. Stop and start the core manually.".into());
        }
        let kernel = self.kernel.as_mut().ok_or("Start Mihomo first")?;
        kernel.write("POST", "/restart", json!({"path":"","payload":""}))?;
        kernel.wait_for_exit();
        self.relaunch(binary)
    }

    pub(super) fn restore_bundled(&mut self, binary: &Path) -> Result<Value> {
        let path = self.custom_binary();
        if !path.is_file() {
            return Err("The bundled core is already in use".into());
        }
        self.stop()?;
        fs::remove_file(path).map_err(|_| "Unable to remove the upgraded core")?;
        self.relaunch(binary)
    }

    pub(super) fn upgrade(&mut self, binary: &Path, alpha: bool, force: bool) -> Result<Value> {
        // Upstream updates its own executable in place. Stage a separate,
        // subscription-free process so failure leaves the installed app intact.
        let dest = self.custom_binary();
        let dir = tempfile::tempdir_in(&self.storage.home)
            .map_err(|_| "Unable to create the upgrade directory")?;
        let candidate = dir.path().join(dest.file_name().unwrap());
        fs::copy(
            if dest.is_file() {
                dest.as_path()
            } else {
                binary
            },
            &candidate,
        )
        .map_err(|_| "Unable to copy the core")?;
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|s| s.local_addr())
            .map_err(|_| "Unable to allocate a temporary port")?
            .port();
        let settings = Preferences {
            mixed_port: port,
            ..Default::default()
        };
        let mut updater = Kernel::launch(&candidate, settings, dir.path())?;
        let response = upgrade_request(&updater, alpha, force)
            .send_string(r#"{"path":"","payload":""}"#)
            .map_err(|_| "Upgrade failed. Check your connection or see if the core is already up to date.")?;
        if response.status() != 200 {
            return Err("Upgrade incomplete".into());
        }
        updater.wait_for_exit();
        drop(updater);
        // Smoke test before replacing the active copy.
        drop(Kernel::launch(&candidate, settings, dir.path())?);
        let ws = self.kernel.take().is_some_and(|k| k.ws);
        if fs::rename(candidate, &dest).is_err() {
            self.launch(binary, ws).or_else(|e| {
                Settings::disable(&self.storage.backup)?;
                Err(e)
            })?;
            return Err("Unable to install the upgraded core".into());
        }
        match self.launch(binary, ws) {
            Ok(mut state) => {
                state["status"] = self.status();
                Ok(state)
            }
            Err(e) => {
                Settings::disable(&self.storage.backup)?;
                Err(format!("{e}. Restore the bundled core."))
            }
        }
    }
}

pub(super) fn upgrade_request(kernel: &Kernel, alpha: bool, force: bool) -> ureq::Request {
    kernel
        .request("POST", "/upgrade")
        .query("channel", if alpha { "alpha" } else { "release" })
        .query("force", if force { "true" } else { "false" })
        .timeout(Duration::from_secs(120))
        .set("Content-Type", "application/json")
}
