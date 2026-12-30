use crate::{Result, storage};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::Path;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::Settings;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::Settings;

#[cfg(not(any(windows, target_os = "macos")))]
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct Settings;

#[cfg(not(any(windows, target_os = "macos")))]
impl SystemProxy for Settings {
    fn read(_: Option<&Self>) -> Result<Self> {
        Err("System proxy control is unavailable on this platform".into())
    }
    fn local(&self, _: u16) -> Self {
        Settings
    }
    fn write(&self) -> Result<()> {
        Err("System proxy control is unavailable on this platform".into())
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Backup<T> {
    original: T,
    port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending: Option<u16>,
}

pub(crate) trait SystemProxy: Clone + Serialize + DeserializeOwned + PartialEq {
    // On macOS the original service can differ from the current default route.
    fn read(original: Option<&Self>) -> Result<Self>;
    fn local(&self, port: u16) -> Self;
    fn write(&self) -> Result<()>;

    fn restored(&self, local: &Self, original: &Self) -> Self {
        if self == local {
            original.clone()
        } else {
            self.clone()
        }
    }

    fn backup(path: &Path) -> Result<Option<Backup<Self>>> {
        storage::read(path)
            .map_err(|_| "Unable to read the system proxy backup. Check system-proxy.json.".into())
    }

    // The switch tracks ownership. Report drift without silently changing a new
    // network service or overwriting another application's settings.
    fn check(path: &Path) -> Result<()> {
        if let Some(Backup {
            original,
            port,
            pending,
        }) = Self::backup(path)?
            && (pending.is_some() || Self::read(None)? != original.local(port))
        {
            return Err("The network service or proxy changed. Turn off the system proxy and re-enable it if needed.".into());
        }
        Ok(())
    }

    fn disable(path: &Path) -> Result<()> {
        let Some(Backup {
            original,
            port,
            pending,
        }) = Self::backup(path)?
        else {
            return Ok(());
        };
        let current = Self::read(Some(&original))?;
        let mut restored = current.restored(&original.local(port), &original);
        if let Some(next) = pending {
            restored = restored.restored(&original.local(next), &original);
        }
        if current != restored {
            restored.write()?;
            if Self::read(Some(&original))? != restored {
                return Err("System proxy settings have not been restored. Check your network settings and try again.".into());
            }
        }
        std::fs::remove_file(path).map_err(|_| "Unable to remove the system proxy backup".into())
    }

    // Keep the original system settings throughout a port change. During the
    // OS write either endpoint may need recovery after an interrupted save.
    fn change_port(path: &Path, from: u16, to: u16) -> Result<()> {
        let mut backup = Self::backup(path)?.ok_or("System proxy backup not found")?;
        let current = backup.original.local(from);
        if backup.port != from || backup.pending.is_some() || Self::read(None)? != current {
            return Err("The system proxy changed. Disable it before changing ports.".into());
        }
        let next = backup.original.local(to);
        backup.pending = Some(to);
        let save = |backup: &Backup<Self>| {
            storage::write(path, backup).map_err(|_| "Unable to save the system proxy backup")
        };
        save(&backup)?;
        let result = next.write().and_then(|_| {
            if Self::read(Some(&backup.original))? != next {
                return Err("The new system proxy port did not take effect".into());
            }
            backup.port = to;
            backup.pending = None;
            save(&backup)?;
            Ok(())
        });
        if result.is_err() {
            if Self::read(Some(&backup.original))? == next {
                current.write()?;
            }
            backup.port = from;
            backup.pending = None;
            save(&backup)?;
        }
        result
    }

    fn enable(path: &Path, port: u16) -> Result<()> {
        if path
            .try_exists()
            .map_err(|_| "Unable to check the system proxy backup")?
        {
            return Err("Disable the system proxy managed by Kashton first".into());
        }
        let original = Self::read(None)?;
        let local = original.local(port);
        if local == original {
            return Err(
                "This proxy address is already in use. Disable the other proxy first.".into(),
            );
        }
        let backup = Backup {
            original,
            port,
            pending: None,
        };
        storage::write(path, &backup).map_err(|_| "Unable to back up system proxy settings")?;
        let result = local.write().and_then(|_| {
            if Self::read(Some(&backup.original))? != local {
                return Err("System proxy settings did not take effect".into());
            }
            Ok(())
        });
        if result.is_err() {
            Self::disable(path)?;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Copy, Clone, Serialize, Deserialize, PartialEq)]
    struct Mock(u16);
    thread_local! {
        static CURRENT: Cell<u16> = const { Cell::new(3128) };
        static FAIL_WRITE: Cell<bool> = const { Cell::new(false) };
    }
    impl SystemProxy for Mock {
        fn read(_: Option<&Self>) -> Result<Self> {
            Ok(Mock(CURRENT.get()))
        }
        fn local(&self, port: u16) -> Self {
            Mock(port)
        }
        fn write(&self) -> Result<()> {
            if FAIL_WRITE.get() {
                return Err("denied".into());
            }
            CURRENT.set(self.0);
            Ok(())
        }
    }

    #[test]
    fn backup_survives_failed_restore_and_respects_external_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.json");
        Mock::enable(&path, 7890).unwrap();
        assert_eq!(CURRENT.get(), 7890);
        assert!(Mock::enable(&path, 9999).is_err());
        FAIL_WRITE.set(true);
        assert!(Mock::disable(&path).is_err());
        assert!(path.exists());
        FAIL_WRITE.set(false);
        Mock::disable(&path).unwrap();
        assert_eq!(CURRENT.get(), 3128);
        assert!(!path.exists());

        Mock::enable(&path, 7890).unwrap();
        Mock::check(&path).unwrap();
        CURRENT.set(1234);
        assert!(Mock::check(&path).is_err());
        Mock::disable(&path).unwrap();
        assert_eq!(CURRENT.get(), 1234);
        assert!(!path.exists());
    }

    #[test]
    fn port_change_keeps_original_backup_and_does_not_override_external_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.json");
        Mock::enable(&path, 7890).unwrap();
        Mock::change_port(&path, 7890, 9000).unwrap();
        assert_eq!(CURRENT.get(), 9000);
        Mock::check(&path).unwrap();
        FAIL_WRITE.set(true);
        assert!(Mock::change_port(&path, 9000, 9001).is_err());
        FAIL_WRITE.set(false);
        Mock::check(&path).unwrap();
        assert_eq!(CURRENT.get(), 9000);
        Mock::disable(&path).unwrap();
        assert_eq!(CURRENT.get(), 3128);

        Mock::enable(&path, 7890).unwrap();
        CURRENT.set(8000);
        assert!(Mock::change_port(&path, 7890, 9000).is_err());
        assert_eq!(CURRENT.get(), 8000);
    }

    #[test]
    fn interrupted_port_change_recovers_either_endpoint() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.json");
        for port in [7890, 9000] {
            let backup = Backup {
                original: Mock(3128),
                port: 7890,
                pending: Some(9000),
            };
            storage::write(&path, &backup).unwrap();
            CURRENT.set(port);
            Mock::disable(&path).unwrap();
            assert_eq!(CURRENT.get(), 3128);
            assert!(!path.exists());
        }
    }

    #[test]
    fn failed_enable_leaves_original_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.json");
        FAIL_WRITE.set(true);
        assert!(Mock::enable(&path, 7890).is_err());
        assert_eq!(CURRENT.get(), 3128);
        assert!(!path.exists());
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    #[ignore = "requires an active network service; read-only"]
    fn read_native_settings() {
        let original = Settings::read(None).unwrap();
        assert!(Settings::read(Some(&original)).unwrap() == original);
        let local = original.local(7890);
        assert!(local.restored(&local, &original) == original);
    }
}
