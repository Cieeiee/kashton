use crate::Result;
use std::{
    ffi::{OsStr, OsString},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
    ptr::{null, null_mut},
};
use uuid::Uuid;
use windows_sys::Win32::{
    NetworkManagement::{
        IpHelper::{
            ConvertInterfaceAliasToLuid, ConvertInterfaceIndexToLuid, ConvertInterfaceLuidToAlias,
            GetBestInterface,
        },
        Ndis::NET_LUID_LH,
    },
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        SystemInformation::GetSystemWindowsDirectoryW,
    },
    UI::{
        Shell::{FOLDERID_ProgramFiles, IsUserAnAdmin, SHGetKnownFolderPath, ShellExecuteW},
        WindowsAndMessaging::SW_HIDE,
    },
};

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

pub(super) fn elevated() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

pub(super) fn exists(name: &str) -> bool {
    let mut luid = NET_LUID_LH::default();
    unsafe { ConvertInterfaceAliasToLuid(wide(name).as_ptr(), &mut luid) == 0 }
}

pub(super) fn id(name: &str) -> Option<u64> {
    let mut luid = NET_LUID_LH::default();
    unsafe {
        (ConvertInterfaceAliasToLuid(wide(name).as_ptr(), &mut luid) == 0).then_some(luid.Value)
    }
}

pub(super) fn has_routes(_: &str, owned: Option<u64>) -> Result<bool> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIpForwardTable2};
    let Some(owned) = owned else { return Ok(false) };
    let mut table = null_mut();
    unsafe {
        if GetIpForwardTable2(0, &mut table) != 0 || table.is_null() {
            return Err("Unable to check the Windows routing table".into());
        }
        let rows =
            std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let found = rows.iter().any(|row| row.InterfaceLuid.Value == owned);
        FreeMibTable(table.cast());
        Ok(found)
    }
}

pub(super) fn outbound() -> Result<String> {
    let mut index = 0;
    let mut luid = NET_LUID_LH::default();
    let mut alias = [0u16; 257];
    // Route table lookup only. No packet is sent.
    unsafe {
        if GetBestInterface(u32::from_ne_bytes([1, 1, 1, 1]), &mut index) != 0
            || ConvertInterfaceIndexToLuid(index, &mut luid) != 0
            || ConvertInterfaceLuidToAlias(&luid, alias.as_mut_ptr(), alias.len()) != 0
        {
            return Err(
                "No default outbound interface found. Check your network connection.".into(),
            );
        }
    }
    String::from_utf16(&alias[..alias.iter().position(|&v| v == 0).unwrap_or(alias.len())])
        .map_err(|_| "Unable to read the outbound interface name".into())
}

pub(crate) fn system_root() -> Result<PathBuf> {
    let mut path = [0u16; 260];
    let len = unsafe { GetSystemWindowsDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
    if len == 0 || len >= path.len() {
        return Err("Unable to locate the Windows system directory".into());
    }
    Ok(OsString::from_wide(&path[..len]).into())
}

pub(super) fn private_root() -> Result<PathBuf> {
    let mut path = null_mut();
    // Program Files is writable by administrators only. Do not use TEMP
    // inherited from the non-elevated process for staging an executable.
    unsafe {
        if SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, null_mut(), &mut path) < 0
            || path.is_null()
        {
            return Err("Unable to locate Program Files".into());
        }
        let mut len = 0;
        while *path.add(len) != 0 {
            len += 1;
        }
        let dir = OsString::from_wide(std::slice::from_raw_parts(path, len));
        CoTaskMemFree(path.cast());
        Ok(dir.into())
    }
}

pub(super) struct Authorization(std::sync::mpsc::Receiver<Result<()>>);

impl Authorization {
    pub(super) fn check(&mut self) -> Result<()> {
        self.0.try_recv().unwrap_or(Ok(()))
    }
}

pub(super) fn authorize(port: u16, nonce: Uuid) -> Result<Authorization> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .spawn(move || {
            let _ = tx.send(request_uac(port, nonce));
        })
        .map_err(|_| "Unable to request Windows administrator access")?;
    Ok(Authorization(rx))
}

fn request_uac(port: u16, nonce: Uuid) -> Result<()> {
    let exe = wide(std::env::current_exe().map_err(|_| "Unable to locate Kashton")?);
    let args = wide(format!("--tun-worker {port} {nonce}"));
    let cwd = wide(system_root()?.join("System32"));
    unsafe {
        let com = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let result = ShellExecuteW(
            null_mut(),
            wide("runas").as_ptr(),
            exe.as_ptr(),
            args.as_ptr(),
            cwd.as_ptr(),
            SW_HIDE,
        );
        let error = std::io::Error::last_os_error();
        if com >= 0 {
            CoUninitialize();
        }
        if result as isize <= 32 {
            return Err(if error.raw_os_error() == Some(1223) {
                "Windows UAC request canceled"
            } else {
                "Windows denied access or the TUN helper could not start"
            }
            .into());
        }
    }
    Ok(())
}
