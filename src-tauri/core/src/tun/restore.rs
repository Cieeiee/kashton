use super::{Result, TunSettings, platform};
use crate::{Storage, storage};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

// The gateway owns a previously absent adapter, its routes and adapter-local
// DNS. Do not replay a stale physical route or DNS snapshot across Wi-Fi/VPN changes.
#[derive(Serialize, Deserialize)]
pub(super) struct Journal {
    pub device: String,
    id: Option<u64>,
    default_before: Option<String>,
    pub outbound_before: String,
}

impl Journal {
    pub fn prepare(settings: &mut TunSettings, original: &str, path: &Path) -> Result<Self> {
        if settings.device.is_empty() {
            #[cfg(target_os = "macos")]
            {
                settings.device = (0..1024)
                    .map(|n| format!("utun{n}"))
                    .find(|s| !platform::exists(s))
                    .ok_or("No utun device available")?;
            }
            #[cfg(windows)]
            {
                settings.device = "MihomoDesktop".into();
            }
        }
        if platform::exists(&settings.device) {
            return Err("Virtual adapter already exists. Choose another name.".into());
        }
        let journal = Self {
            device: settings.device.clone(),
            id: None,
            default_before: platform::outbound().ok(),
            outbound_before: original.to_owned(),
        };
        journal.save(path)?;
        Ok(journal)
    }

    pub fn activated(&mut self, device: String, path: &Path) -> Result<()> {
        self.id = Some(platform::id(&device).ok_or("Unable to verify virtual adapter identity")?);
        self.device = device;
        self.save(path)
    }

    fn save(&self, path: &Path) -> Result<()> {
        storage::write(path, self).map_err(|_| "Unable to save the TUN recovery record".into())
    }

    fn restored(&self) -> Result<bool> {
        // A different device can take the same name. Never remove it.
        if let Some(id) = platform::id(&self.device)
            && self.id.is_none_or(|ours| ours == id)
        {
            return Ok(false);
        }
        if platform::has_routes(&self.device, self.id)? {
            return Ok(false);
        }
        if self.default_before.is_some() && platform::outbound().is_err() {
            return Ok(false);
        }
        Ok(true)
    }
}

pub(crate) fn restore(storage: &Storage) -> Result<()> {
    let Some(journal) = storage::read::<Journal>(&storage.tun)
        .map_err(|_| "Unable to read tun-recovery.json. Check the recovery record.")?
    else {
        return Ok(());
    };
    let end = Instant::now() + Duration::from_secs(4);
    loop {
        if journal.restored()? {
            return std::fs::remove_file(&storage.tun)
                .map_err(|_| "Unable to remove the TUN recovery record".into());
        }
        if Instant::now() >= end {
            return Err(format!(
                "Could not confirm release of {} and restoration of the default route. Check connectivity and retry Network repair.",
                journal.device
            ));
        }
        thread::sleep(Duration::from_millis(150));
    }
}
