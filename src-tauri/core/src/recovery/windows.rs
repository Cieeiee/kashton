use crate::Result;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

// A non-inheritable handle keeps the entire job tied to the owning process.
// Attach before writing any configuration, including for the elevated gateway.
pub fn contain(child: &std::process::Child) -> Result<OwnedHandle> {
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return Err("Unable to create a job for the core process".into());
        }
        let handle = OwnedHandle::from_raw_handle(raw);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
        {
            return Err("Unable to enable core crash protection".into());
        }
        Ok(handle)
    }
}

use std::{os::windows::process::CommandExt, path::Path, process::Command};
use windows_sys::Win32::System::{
    Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    },
    Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
    },
};

// Only old builds without a job can leave an independent process. Use CIM
// only for an orphan already matched by image path. The PID is numeric and
// the paths are compared as data in Rust, never interpolated into a script.
fn matches_command(pid: u32, binary: &Path, home: &Path) -> bool {
    let Ok(root) = crate::tun::windows::system_root() else {
        return false;
    };
    let script = format!(
        r#"[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); (Get-CimInstance Win32_Process -Filter 'ProcessId={pid}' -OperationTimeoutSec 3).CommandLine"#
    );
    let Ok(output) = Command::new(root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(0x08000000)
        .output()
    else {
        return false;
    };
    let home = home.to_string_lossy();
    let home = if home.contains([' ', '\t']) {
        format!("\"{home}\"")
    } else {
        home.to_string()
    };
    output.status.success()
        && String::from_utf8_lossy(&output.stdout).trim_end()
            == format!("\"{}\" -d {home} -f -", binary.display())
}

pub fn reap(home: &Path) -> Result<usize> {
    let bundled = std::env::current_exe()
        .map_err(|_| "Unable to locate the core")?
        .with_file_name("mihomo.exe");
    let custom = home.with_file_name("mihomo.exe");
    let mut count = 0;
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return Err("Unable to check for orphaned cores".into());
        }
        let _snapshot = OwnedHandle::from_raw_handle(snap);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Process32FirstW(snap, &mut entry);
        let mut live = std::collections::HashSet::new();
        let mut candidates = Vec::new();
        while found != 0 {
            live.insert(entry.th32ProcessID);
            let end = entry
                .szExeFile
                .iter()
                .position(|&v| v == 0)
                .unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..end]).eq_ignore_ascii_case("mihomo.exe")
            {
                candidates.push((entry.th32ProcessID, entry.th32ParentProcessID));
            }
            found = Process32NextW(snap, &mut entry);
        }
        for (pid, parent) in candidates {
            if parent == 0 || live.contains(&parent) {
                continue;
            }
            let raw = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
                0,
                pid,
            );
            if raw.is_null() {
                continue;
            }
            let _target = OwnedHandle::from_raw_handle(raw);
            let mut path = vec![0u16; 32768];
            let mut len = path.len() as u32;
            if QueryFullProcessImageNameW(raw, 0, path.as_mut_ptr(), &mut len) == 0 {
                continue;
            }
            let image = std::path::PathBuf::from(String::from_utf16_lossy(&path[..len as usize]));
            if image != bundled && image != custom {
                continue;
            }
            let matches = matches_command(pid, &image, home);
            if WaitForSingleObject(raw, 0) == 0 {
                continue;
            }
            if !matches {
                continue;
            }
            if TerminateProcess(raw, 1) == 0 || WaitForSingleObject(raw, 2000) != 0 {
                return Err("Unable to terminate the orphaned Mihomo core".into());
            }
            count += 1;
        }
    }
    Ok(count)
}
