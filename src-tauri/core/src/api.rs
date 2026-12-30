use crate::{Kernel, Result, Runtime};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io::Read, time::Duration};

pub(crate) const TEST_URL: &str = "https://www.gstatic.com/generate_204";

pub(crate) fn segment(name: &str) -> Result<String> {
    if matches!(name, "" | "." | "..") || name.chars().any(char::is_control) {
        return Err("Invalid name".into());
    }
    Ok(url::form_urlencoded::byte_serialize(name.as_bytes())
        .collect::<String>()
        .replace('+', "%20"))
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Api {
    Groups,
    Group { name: String },
    GroupDelay { name: String },
    Proxies,
    Proxy { name: String },
    ProxyDelay { name: String },
    Unfix { name: String },
    Pin { name: String, node: String },
    Providers,
    ProviderNode { provider: String, name: String },
    CheckProvider { name: String },
    ReloadProvider { name: String },
    RuleProviders,
    UpdateRules { name: String },
    Dns { name: String, record: String },
    FlushDns,
    FlushFakeIp,
    GeoConfig,
    GeoUpgrade,
    UpgradeUi,
    Read { key: String },
    Save { key: String, data: String },
    Delete { key: String },
    Gc,
    Profile { report: Report },
    Export { report: Report },
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Report {
    Index,
    Heap,
    Allocs,
}

#[derive(PartialEq)]
enum Format {
    Json,
    Text,
    Index,
    Storage,
    Empty,
    Download,
}

// Only allow specific controller operations. Requests own their credentials so
// the runtime lock can be released before downloads, DNS queries and probes.
pub struct ApiCall {
    request: ureq::Request,
    body: Option<String>,
    format: Format,
    debug: bool,
}

impl Runtime {
    pub fn prepare(&mut self, api: Api) -> Result<ApiCall> {
        let kernel = self.kernel.as_mut().ok_or("Start Mihomo first")?;
        kernel.alive()?;
        api.prepare(kernel, TEST_URL)
    }
}

impl Api {
    pub(crate) fn prepare(self, kernel: &Kernel, target: &str) -> Result<ApiCall> {
        use Api::*;
        let debug = matches!(self, Gc | Profile { .. } | Export { .. });
        let mut body = None;
        let mut format = Format::Json;
        let mut timeout = 10;
        let delay = |path: String| {
            kernel
                .request("GET", &path)
                .query("url", target)
                .query("timeout", "5000")
                .query("expected", "204")
        };
        let request = match self {
            Groups => kernel.request("GET", "/group"),
            Group { name } => kernel.request("GET", &format!("/group/{}", segment(&name)?)),
            GroupDelay { name } => {
                delay(format!("/group/{}/delay", segment(&name)?)).query("keep-fixed", "true")
            }
            Proxies => kernel.request("GET", "/proxies"),
            Proxy { name } => kernel.request("GET", &format!("/proxies/{}", segment(&name)?)),
            ProxyDelay { name } => delay(format!("/proxies/{}/delay", segment(&name)?)),
            Pin { ref name, .. } | Unfix { ref name } => {
                let path = format!("/proxies/{}", segment(name)?);
                let info = kernel.get(&path)?;
                if !matches!(info["type"].as_str(), Some("URLTest" | "Fallback")) {
                    return Err("Only URL test and fallback groups support pinned nodes".into());
                }
                format = Format::Empty;
                if let Pin { node, .. } = self {
                    body = Some(json!({"name":node}).to_string());
                    kernel.request("PUT", &path)
                } else {
                    kernel.request("DELETE", &path)
                }
            }
            Providers => kernel.request("GET", "/providers/proxies"),
            ProviderNode { provider, name } => {
                if name == "healthcheck" {
                    return Err("This name conflicts with the core health check path".into());
                }
                kernel.request(
                    "GET",
                    &format!(
                        "/providers/proxies/{}/{}",
                        segment(&provider)?,
                        segment(&name)?
                    ),
                )
            }
            ReloadProvider { name } => {
                format = Format::Empty;
                kernel.request("PUT", &format!("/providers/proxies/{}", segment(&name)?))
            }
            CheckProvider { name } => {
                format = Format::Empty;
                timeout = 120;
                kernel.request(
                    "GET",
                    &format!("/providers/proxies/{}/healthcheck", segment(&name)?),
                )
            }
            RuleProviders => kernel.request("GET", "/providers/rules"),
            UpdateRules { name } => {
                format = Format::Empty;
                timeout = 60;
                kernel.request("PUT", &format!("/providers/rules/{}", segment(&name)?))
            }
            Dns { name, record } => {
                if !matches!(
                    record.as_str(),
                    "A" | "AAAA"
                        | "CNAME"
                        | "NS"
                        | "MX"
                        | "TXT"
                        | "PTR"
                        | "SRV"
                        | "SOA"
                        | "HTTPS"
                        | "CAA"
                ) {
                    return Err("Unsupported DNS record type".into());
                }
                let host = url::Host::parse(name.trim())
                    .map_err(|_| "Enter a valid domain name")?
                    .to_string();
                if host.len() > 254
                    || host.trim_end_matches('.').split('.').any(|s| {
                        s.is_empty()
                            || s.len() > 63
                            || !s
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                    })
                {
                    return Err("Enter a valid domain name".into());
                }
                kernel
                    .request("GET", "/dns/query")
                    .query("name", &host)
                    .query("type", &record)
            }
            FlushDns | FlushFakeIp | GeoConfig | GeoUpgrade | UpgradeUi => {
                format = Format::Empty;
                let path = match self {
                    FlushDns => "/cache/dns/flush",
                    FlushFakeIp => "/cache/fakeip/flush",
                    UpgradeUi => "/upgrade/ui",
                    GeoConfig => "/configs/geo",
                    _ => "/upgrade/geo",
                };
                if matches!(self, GeoConfig | GeoUpgrade) {
                    body = Some(json!({"path":"","payload":""}).to_string());
                }
                timeout = 120;
                kernel.request("POST", path)
            }
            Read { ref key } | Save { ref key, .. } | Delete { ref key } => {
                let path = format!("/storage/{}", segment(key)?);
                format = Format::Empty;
                match self {
                    Save { data, .. } => {
                        if data.len() > 1 << 20 || serde_json::from_str::<Value>(&data).is_err() {
                            return Err("Enter valid JSON up to 1 MiB".into());
                        }
                        body = Some(data);
                        kernel.request("PUT", &path)
                    }
                    Delete { .. } => kernel.request("DELETE", &path),
                    _ => {
                        format = Format::Storage;
                        kernel.request("GET", &path)
                    }
                }
            }
            Gc => {
                format = Format::Empty;
                kernel.request("PUT", "/debug/gc")
            }
            Export { report } => {
                format = Format::Download;
                kernel.request(
                    "GET",
                    match report {
                        Report::Index => return Err("Select a heap or allocation report".into()),
                        Report::Heap => "/debug/pprof/heap?raw=true",
                        Report::Allocs => "/debug/pprof/allocs?raw=true",
                    },
                )
            }
            Profile { report } => {
                format = Format::Text;
                kernel.request(
                    "GET",
                    match report {
                        Report::Index => {
                            format = Format::Index;
                            "/debug/pprof/"
                        }
                        Report::Heap => "/debug/pprof/heap?debug=1",
                        Report::Allocs => "/debug/pprof/allocs?debug=1",
                    },
                )
            }
        };
        Ok(ApiCall {
            request: request.timeout(Duration::from_secs(timeout)),
            body,
            format,
            debug,
        })
    }
}

impl ApiCall {
    #[cfg(test)]
    pub fn run(self) -> Result<Value> {
        self.execute(None)
    }

    pub fn execute(self, downloads: Option<&std::path::Path>) -> Result<Value> {
        let response = if let Some(body) = self.body {
            self.request
                .set("Content-Type", "application/json")
                .send_string(&body)
        } else {
            self.request.call()
        };
        let response = response.map_err(|e| match e {
            ureq::Error::Status(404, _) if self.debug => {
                "Set the log level to Debug and restart the core".into()
            }
            ureq::Error::Status(404, _) => "Item not found. Refresh the list.".into(),
            ureq::Error::Status(504, _) => "The test timed out or returned no results".into(),
            ureq::Error::Status(code, _) => {
                format!("Core request failed (HTTP {code}). Check your configuration and network.")
            }
            _ => "The request timed out or the core disconnected".into(),
        })?;
        if !(200..300).contains(&response.status()) {
            return Err("Unexpected response from the core".into());
        }
        if self.format == Format::Empty {
            return Ok(Value::Null);
        }
        if self.format == Format::Download {
            let dir = downloads.ok_or("Downloads folder not found")?;
            let mut temp = tempfile::Builder::new()
                .prefix("mihomo-")
                .suffix(".pprof")
                .tempfile_in(dir)
                .map_err(|_| "Unable to create a report in Downloads")?;
            let n = std::io::copy(&mut response.into_reader().take((32 << 20) + 1), &mut temp)
                .map_err(|_| "Report download failed")?;
            if n == 0 || n > 32 << 20 {
                return Err("Report is empty or exceeds 32 MiB".into());
            }
            let (_, path) = temp.keep().map_err(|_| "Unable to save the report")?;
            return Ok(json!(path));
        }
        let mut data = String::new();
        response
            .into_reader()
            .take((32 << 20) + 1)
            .read_to_string(&mut data)
            .map_err(|_| "Unable to read response")?;
        if data.len() > 32 << 20 {
            return Err("Core response too large".into());
        }
        match self.format {
            Format::Index => Ok(Value::String(
                data.split("</tr>")
                    .map(|row| {
                        row.split('<')
                            .filter_map(|s| s.split_once('>'))
                            .map(|(_, s)| s.trim())
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            )),
            Format::Text | Format::Storage => Ok(Value::String(data.trim().to_string())),
            _ => serde_json::from_str(&data).map_err(|_| "Malformed core response".into()),
        }
    }
}

#[cfg(test)]
pub(crate) use tests::check_maintenance;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_paths_are_one_segment() {
        for invalid in ["", ".", "..", "bad\n"] {
            assert!(segment(invalid).is_err());
        }
        assert_eq!(segment("a/b +?#").unwrap(), "a%2Fb%20%2B%3F%23");
        assert!(
            serde_json::from_value::<Api>(
                json!({"kind":"proxy","name":"DIRECT","path":"/upgrade"})
            )
            .is_err()
        );
    }

    pub(crate) fn check_maintenance(kernel: &Kernel) {
        let upgrade = crate::maintenance::upgrade_request(kernel, false, false);
        assert_eq!(upgrade.method(), "POST");
        assert!(
            upgrade
                .url()
                .ends_with("/upgrade?channel=release&force=false")
        );
        let alpha = crate::maintenance::upgrade_request(kernel, true, true);
        assert!(alpha.url().ends_with("/upgrade?channel=alpha&force=true"));
        let groups: Api =
            serde_json::from_value(json!({"kind":"groups","path":"/upgrade"})).unwrap();
        let group = groups.prepare(kernel, TEST_URL).unwrap();
        assert!(group.request.url().ends_with("/group"));
        for (api, path) in [
            (Api::GeoConfig, "/configs/geo"),
            (Api::GeoUpgrade, "/upgrade/geo"),
            (Api::UpgradeUi, "/upgrade/ui"),
        ] {
            let call = api.prepare(kernel, TEST_URL).unwrap();
            assert_eq!(call.request.method(), "POST");
            assert!(call.request.url().ends_with(path));
        }
    }
}
