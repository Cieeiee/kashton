use crate::{Result, Settings, Storage, SystemProxy, tun};
use std::{
    ffi::OsStr,
    io::{Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{contain, watch_kernel};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::contain;

pub(crate) struct Guard(Child);

impl Guard {
    pub fn spawn(mode: &str, arg: &OsStr) -> Result<Self> {
        let mut command =
            Command::new(std::env::current_exe().map_err(|_| "Unable to locate Kashton")?);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut guard = Self(
            command
                .arg(mode)
                .arg(arg)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| "Unable to start the crash protection helper")?,
        );
        let mut output = guard.0.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let mut ready = [0];
            let _ = tx.send(output.read_exact(&mut ready).is_ok() && ready == [1]);
        });
        if rx.recv_timeout(Duration::from_secs(5)) != Ok(true) {
            let _ = guard.0.kill();
            return Err("Unable to initialize crash protection".into());
        }
        Ok(guard)
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(mut input) = self.0.stdin.take() {
            let _ = input.write_all(&[1]);
        }
        for _ in 0..50 {
            if !self.alive() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// A normal shutdown sends a byte after cleanup. EOF (including a broken
// Windows pipe) means the owner disappeared without completing cleanup.
fn watch() -> Result<bool> {
    let mut out = std::io::stdout().lock();
    out.write_all(&[1])
        .and_then(|_| out.flush())
        .map_err(|_| "Unable to confirm crash protection")?;
    let mut byte = [0];
    Ok(std::io::stdin().read_exact(&mut byte).is_err() || byte != [1])
}

pub fn watch_network(dir: &Path) -> Result<()> {
    if !watch()? {
        return Ok(());
    }
    // The dying process may still be releasing its file descriptors. A new
    // owner acquiring the lock first performs the same recovery at startup.
    for _ in 0..30 {
        if let Ok(storage) = Storage::open(dir) {
            return recover(&storage).map(|_| ());
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

pub fn recover(storage: &Storage) -> Result<usize> {
    let proxy = Settings::disable(&storage.backup);
    #[cfg(target_os = "macos")]
    let orphans = std::env::current_exe()
        .map_err(|_| "Unable to locate the core".to_string())
        .and_then(|exe| macos::reap(&storage.home, &exe.with_file_name("mihomo")));
    #[cfg(windows)]
    let orphans = windows::reap(&storage.home);
    #[cfg(not(any(windows, target_os = "macos")))]
    let orphans: Result<usize> = Ok(0);
    let network = tun::restore(storage);
    combine([proxy, network, orphans.clone().map(|_| ())])?;
    orphans
}

pub fn combine(results: impl IntoIterator<Item = Result<()>>) -> Result<()> {
    let mut errors = results
        .into_iter()
        .filter_map(Result::err)
        .collect::<Vec<_>>();
    errors.dedup();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(" · "))
    }
}
