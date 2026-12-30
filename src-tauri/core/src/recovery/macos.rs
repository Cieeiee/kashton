use super::{Guard, watch};
use crate::Result;
use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path, thread, time::Duration};

#[derive(Clone, Copy, PartialEq)]
struct Identity {
    pid: i32,
    start: (u64, u64),
}

fn identity(pid: i32) -> Option<(Identity, u32)> {
    if pid <= 1 {
        return None;
    }
    unsafe {
        let mut info = std::mem::zeroed::<libc::proc_bsdinfo>();
        let len = size_of_val(&info) as i32;
        if libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            std::ptr::from_mut(&mut info).cast(),
            len,
        ) != len
            || info.pbi_uid != libc::geteuid()
        {
            return None;
        }
        Some((
            Identity {
                pid,
                start: (info.pbi_start_tvsec, info.pbi_start_tvusec),
            },
            info.pbi_ppid,
        ))
    }
}

impl Identity {
    fn orphan(self) -> bool {
        identity(self.pid) == Some((self, 1))
    }

    fn terminate(self) -> Result<()> {
        for signal in [libc::SIGTERM, libc::SIGKILL] {
            if !self.orphan() {
                return Ok(());
            }
            unsafe {
                libc::kill(self.pid, signal);
            }
            for _ in 0..40 {
                thread::sleep(Duration::from_millis(25));
                if !self.orphan() {
                    return Ok(());
                }
            }
        }
        Err("Unable to stop the orphaned Mihomo core".into())
    }
}

// Only accept a sibling of the guard. Record its birth time before the parent
// sends a configuration. Never accept a PID from the TUN control connection.
pub fn watch_kernel(pid: i32) -> Result<()> {
    let (target, parent) = identity(pid).ok_or("Core exited")?;
    if parent <= 1
        || parent != std::os::unix::process::parent_id()
        || executable(pid).as_deref().and_then(Path::file_name) != Some(OsStr::new("mihomo"))
    {
        return Err("Unable to verify child process ownership".into());
    }
    if watch()? {
        for _ in 0..80 {
            if target.orphan() {
                return target.terminate();
            }
            if identity(pid).map(|p| p.0) != Some(target) {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
    }
    Ok(())
}

pub fn contain(child: &std::process::Child) -> Result<Guard> {
    Guard::spawn("--kernel-guard", OsStr::new(&child.id().to_string()))
}

fn executable(pid: i32) -> Option<std::path::PathBuf> {
    let mut buf = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (n > 0).then(|| Path::new(OsStr::from_bytes(&buf[..n as usize])).to_owned())
}

// KERN_PROCARGS2 returns argc, executable, padding, argv, then environment.
// Match whole arguments so a similarly named process or a path prefix never qualifies.
fn matches_args(pid: i32, binary: &Path, home: &Path) -> bool {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut buf = vec![0u8; 262144];
    let mut len = buf.len();
    if unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    } != 0
        || len < 5
        || buf[..4] != 5i32.to_ne_bytes()
    {
        return false;
    }
    let data = &buf[4..len];
    let Some(end) = data.iter().position(|&b| b == 0) else {
        return false;
    };
    let Some(offset) = data[end..].iter().position(|&b| b != 0) else {
        return false;
    };
    data[end + offset..].split(|&b| b == 0).take(5).eq([
        binary.as_os_str().as_bytes(),
        b"-d",
        home.as_os_str().as_bytes(),
        b"-f",
        b"-",
    ])
}

// Called only under the runtime lock. Also covers releases predating the guards.
pub fn reap(home: &Path, bundled: &Path) -> Result<usize> {
    let custom = home.with_file_name("mihomo");
    let mut pids = vec![0i32; 65536];
    let n = unsafe {
        libc::proc_listallpids(
            pids.as_mut_ptr().cast(),
            std::mem::size_of_val(&pids[..]) as i32,
        )
    };
    if n <= 0 {
        return Err("Unable to check for orphaned cores".into());
    }
    let mut count = 0;
    for &pid in pids.iter().take(n as usize) {
        let Some((target, 1)) = identity(pid) else {
            continue;
        };
        let Some(path) = executable(pid) else {
            continue;
        };
        if (path == bundled || path == custom) && matches_args(pid, &path, home) && target.orphan()
        {
            target.terminate()?;
            count += 1;
        }
    }
    Ok(count)
}
