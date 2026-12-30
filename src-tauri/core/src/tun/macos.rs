use crate::Result;
use std::{
    ffi::{CString, c_char},
    io::Read,
    path::PathBuf,
    process::{Child, Command, Stdio},
};
use uuid::Uuid;

unsafe extern "C" {
    fn geteuid() -> u32;
    fn if_nametoindex(name: *const c_char) -> u32;
}

pub(super) fn elevated() -> bool {
    unsafe { geteuid() == 0 }
}

pub(super) fn exists(name: &str) -> bool {
    id(name).is_some()
}

pub(super) fn id(name: &str) -> Option<u64> {
    let name = CString::new(name).ok()?;
    let index = unsafe { if_nametoindex(name.as_ptr()) };
    (index != 0).then_some(index.into())
}

pub(super) fn has_routes(name: &str, owned: Option<u64>) -> Result<bool> {
    if id(name).is_some_and(|now| owned.is_some_and(|old| old != now)) {
        return Ok(false);
    }
    // Numeric output covers both address families. Match the interface column
    // exactly, including the case where utun1 and utun10 coexist.
    let output = Command::new("/usr/sbin/netstat")
        .args(["-rn", "-W"])
        .output()
        .map_err(|_| "Unable to read the system routing table")?;
    if !output.status.success() {
        return Err("Unable to check the system routing table".into());
    }
    Ok(routes_for(&String::from_utf8_lossy(&output.stdout), name))
}

pub(super) fn routes_for(table: &str, name: &str) -> bool {
    let mut column = None;
    for line in table.lines() {
        if line.starts_with("Destination") {
            column = line
                .split_whitespace()
                .position(|v| v == "Netif" || v == "Iface");
        } else if let Some(i) = column
            && line.split_whitespace().nth(i) == Some(name)
        {
            return true;
        }
    }
    false
}

pub(super) fn outbound() -> Result<String> {
    let result = Command::new("/sbin/route")
        .args(["-n", "get", "default"])
        .output()
        .map_err(|_| "Unable to read the default route")?;
    String::from_utf8_lossy(&result.stdout)
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("interface:")
                .map(|v| v.trim().to_owned())
        })
        .ok_or_else(|| "No default outbound interface found. Check your network connection.".into())
}

pub(super) fn private_root() -> Result<PathBuf> {
    Ok("/private/var/run".into())
}

pub(super) struct Authorization(Child);

impl Drop for Authorization {
    fn drop(&mut self) {
        // Close only our own osascript invocation, including authorization timeouts.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Authorization {
    pub(super) fn check(&mut self) -> Result<()> {
        if self
            .0
            .try_wait()
            .map_err(|_| "Unable to check the authorization process")?
            .is_none()
        {
            return Ok(());
        }
        let mut message = String::new();
        if let Some(stderr) = self.0.stderr.take() {
            let _ = stderr.take(8192).read_to_string(&mut message);
        }
        if message.contains("-128") {
            return Err("macOS administrator authorization canceled".into());
        }
        Err("macOS denied access or the TUN helper could not start. Check app permissions.".into())
    }
}

pub(super) fn authorize(port: u16, nonce: Uuid) -> Result<Authorization> {
    // Pass all arguments as data. Never interpolate paths into AppleScript.
    let script = r#"on run argv
        set workerPath to quoted form of (item 1 of argv)
        set workerPort to quoted form of (item 2 of argv)
        set ticket to quoted form of (item 3 of argv)
        do shell script ("exec " & workerPath & " --tun-worker " & workerPort & " " & ticket) with administrator privileges
    end run"#;
    let result = Command::new("/usr/bin/osascript")
        .args(["-e", script, "--"])
        .arg(std::env::current_exe().map_err(|_| "Unable to locate Kashton")?)
        .arg(port.to_string())
        .arg(nonce.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "Unable to request macOS administrator access")?;
    Ok(Authorization(result))
}
