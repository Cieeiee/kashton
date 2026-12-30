use super::{Result, SystemProxy};
use serde::{Deserialize, Serialize};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{Foundation::GlobalFree, Networking::WinInet::*};

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct Settings {
    flags: u32,
    server: String,
}

// A null connection targets the current user's default LAN settings. Leave
// the bypass list and PAC URL untouched and only switch their mode flags.
fn options(items: &mut [INTERNET_PER_CONN_OPTIONW; 2]) -> INTERNET_PER_CONN_OPTION_LISTW {
    items[0].dwOption = INTERNET_PER_CONN_FLAGS;
    items[1].dwOption = INTERNET_PER_CONN_PROXY_SERVER;
    INTERNET_PER_CONN_OPTION_LISTW {
        dwSize: size_of::<INTERNET_PER_CONN_OPTION_LISTW>() as u32,
        dwOptionCount: items.len() as u32,
        pOptions: items.as_mut_ptr(),
        ..Default::default()
    }
}

impl SystemProxy for Settings {
    fn read(_: Option<&Self>) -> Result<Self> {
        let mut items = [INTERNET_PER_CONN_OPTIONW::default(); 2];
        let mut list = options(&mut items);
        // Read user preferences even when WinINet temporarily disabled auto-detection.
        items[0].dwOption = INTERNET_PER_CONN_FLAGS_UI;
        let mut size = list.dwSize;
        // WinINet allocates the returned UTF-16 string with GlobalAlloc.
        unsafe {
            if InternetQueryOptionW(
                null(),
                INTERNET_OPTION_PER_CONNECTION_OPTION,
                (&raw mut list).cast(),
                &mut size,
            ) == 0
            {
                return Err("Unable to read the Windows system proxy".into());
            }
            let ptr = items[1].Value.pszValue;
            let server = if ptr.is_null() {
                String::new()
            } else {
                let mut len = 0;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                let value = String::from_utf16(std::slice::from_raw_parts(ptr, len));
                GlobalFree(ptr.cast());
                value.map_err(|_| "Invalid system proxy address")?
            };
            Ok(Self {
                flags: items[0].Value.dwValue,
                server,
            })
        }
    }

    fn local(&self, port: u16) -> Self {
        Self {
            flags: PROXY_TYPE_DIRECT | PROXY_TYPE_PROXY,
            server: format!("127.0.0.1:{port}"),
        }
    }

    fn restored(&self, local: &Self, original: &Self) -> Self {
        if self.server != local.server || self.flags & PROXY_TYPE_PROXY == 0 {
            return self.clone();
        }
        // Turning on auto-detect while the manual proxy is active must not
        // leave the manual proxy pointing at a stopped kernel.
        Self {
            flags: original.flags | (self.flags & !local.flags),
            server: original.server.clone(),
        }
    }

    fn write(&self) -> Result<()> {
        let mut server: Vec<_> = self.server.encode_utf16().chain([0]).collect();
        let mut items = [INTERNET_PER_CONN_OPTIONW::default(); 2];
        items[0].Value.dwValue = self.flags;
        items[1].Value.pszValue = server.as_mut_ptr();
        let list = options(&mut items);
        // The list and its backing buffers remain alive through the synchronous call.
        unsafe {
            if InternetSetOptionW(
                null(),
                INTERNET_OPTION_PER_CONNECTION_OPTION,
                (&raw const list).cast(),
                list.dwSize,
            ) == 0
            {
                return Err(
                    "Unable to update the Windows system proxy. Check system policies.".into(),
                );
            }
            InternetSetOptionW(null(), INTERNET_OPTION_SETTINGS_CHANGED, null_mut(), 0);
            InternetSetOptionW(null(), INTERNET_OPTION_REFRESH, null_mut(), 0);
        }
        Ok(())
    }
}
