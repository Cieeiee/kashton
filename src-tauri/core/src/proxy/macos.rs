use super::{Result, SystemProxy};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::ffi::{CStr, CString, c_char, c_void};

unsafe extern "C" {
    fn mihomo_read_proxy(service: *const c_char) -> *mut c_char;
    fn mihomo_write_proxy(json: *const c_char) -> bool;
    fn free(ptr: *mut c_void);
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct Settings {
    service: String,
    values: Map<String, Value>,
}

const PROTOCOLS: [&str; 3] = ["HTTP", "HTTPS", "SOCKS"];
const AUTO: [&str; 2] = ["ProxyAutoConfigEnable", "ProxyAutoDiscoveryEnable"];

impl SystemProxy for Settings {
    fn read(original: Option<&Self>) -> Result<Self> {
        let service = original
            .map(|s| CString::new(s.service.as_str()))
            .transpose()
            .map_err(|_| "Invalid network service ID")?;
        // The native side returns an owned strdup buffer, or null on failure.
        unsafe {
            let ptr = mihomo_read_proxy(service.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()));
            if ptr.is_null() {
                return Err(
                    "Unable to read the macOS system proxy. Check the active network service."
                        .into(),
                );
            }
            let result = serde_json::from_slice(CStr::from_ptr(ptr).to_bytes());
            free(ptr.cast());
            result.map_err(|_| "Invalid macOS system proxy configuration".into())
        }
    }

    fn local(&self, port: u16) -> Self {
        let mut next = self.clone();
        for p in PROTOCOLS {
            next.values.insert(format!("{p}Enable"), json!(1));
            next.values.insert(format!("{p}Proxy"), json!("127.0.0.1"));
            next.values.insert(format!("{p}Port"), json!(port));
            next.values.remove(&format!("{p}User"));
        }
        for key in AUTO {
            next.values.insert(key.into(), json!(0));
        }
        next
    }

    fn write(&self) -> Result<()> {
        let data = CString::new(serde_json::to_vec(self).unwrap()).unwrap();
        if unsafe { mihomo_write_proxy(data.as_ptr()) } {
            Ok(())
        } else {
            Err(
                "Unable to update the macOS system proxy. Check network permissions and try again."
                    .into(),
            )
        }
    }

    fn restored(&self, local: &Self, original: &Self) -> Self {
        let mut next = self.clone();
        // A user may have changed only one protocol since enabling the proxy.
        for p in PROTOCOLS {
            let keys = ["Enable", "Proxy", "Port", "User"].map(|k| format!("{p}{k}"));
            if keys
                .iter()
                .all(|k| self.values.get(k) == local.values.get(k))
            {
                for k in keys {
                    next.reset(&k, original);
                }
            }
        }
        for key in AUTO {
            if self.values.get(key) == local.values.get(key) {
                next.reset(key, original);
            }
        }
        next
    }
}

impl Settings {
    fn reset(&mut self, key: &str, original: &Self) {
        if let Some(value) = original.values.get(key) {
            self.values.insert(key.into(), value.clone());
        } else {
            self.values.remove(key);
        }
    }
}

#[test]
fn restores_only_unchanged_protocols() {
    let original: Settings = serde_json::from_value(json!({
        "service":"wifi",
        "values":{"ProxyAutoConfigEnable":1, "HTTPProxy":"office", "HTTPEnable":0, "HTTPUser":"original"}
    })).unwrap();
    let local = original.local(7890);
    assert_eq!(local.values["HTTPPort"], 7890);
    assert_eq!(local.values["ProxyAutoConfigEnable"], 0);
    assert!(local.restored(&local, &original) == original);
    let mut changed = local.clone();
    changed.values.insert("HTTPSProxy".into(), json!("other"));
    let restored = changed.restored(&local, &original);
    assert_eq!(restored.values["HTTPSProxy"], "other");
    assert_eq!(restored.values["HTTPProxy"], "office");
    assert_eq!(restored.values["HTTPUser"], "original");
    assert!(!restored.values.contains_key("SOCKSPort"));
    assert_eq!(restored.values["ProxyAutoConfigEnable"], 1);
}
