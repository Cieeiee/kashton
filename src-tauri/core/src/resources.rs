//! Download the parent document as bytes. A valid subscription can consist
//! entirely of provider references and would fail a node-only parser.
use crate::{Result, api};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    net::{IpAddr, ToSocketAddrs},
    path::Path,
    sync::Arc,
    time::Duration,
};
use url::Url;

const DOCUMENT_LIMIT: u64 = 16 << 20;
const RESOURCE_LIMIT: u64 = 64 << 20;

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct Provider {
    #[serde(rename = "type")]
    kind: String,
    url: Option<String>,
    #[serde(default)]
    header: BTreeMap<String, Value>,
    payload: Option<Vec<Value>>,
    behavior: Option<String>,
    format: Option<String>,
    filter: Option<String>,
    exclude_filter: Option<String>,
    exclude_type: Option<String>,
    #[serde(rename = "override")]
    overrides: Option<Value>,
}

impl Provider {
    pub fn validate(&self, name: &str, rules: bool) -> Result<()> {
        api::segment(name)?;
        if name.contains(',') || name.trim().is_empty() {
            return Err("Invalid subscription resource name".into());
        }
        match self.kind.as_str() {
            "http" if self.url.as_ref().is_some_and(|url| !url.trim().is_empty()) => (),
            "inline" if self.payload.as_ref().is_some_and(|v| !v.is_empty()) => (),
            _ => return Err("Providers require an HTTP(S) URL or inline payload. Local file references are not allowed.".into()),
        }
        if rules {
            let format = self.format.as_deref().unwrap_or("yaml");
            if !matches!(
                self.behavior.as_deref(),
                Some("domain" | "ipcidr" | "classical")
            ) || !matches!(format, "yaml" | "text" | "mrs")
                || (format == "mrs"
                    && (self.behavior.as_deref() == Some("classical") || self.kind == "inline"))
            {
                return Err("Rule sets require a valid behavior and format".into());
            }
        }
        Ok(())
    }

    // Mihomo may treat an invalid rules file as a provider with no entries.
    // Validate its declared format before switching the live configuration.
    fn validate_rules(&self, bytes: &[u8]) -> Result<()> {
        #[derive(Deserialize)]
        struct List {
            payload: Vec<String>,
        }
        let valid = match self.format.as_deref().unwrap_or("yaml") {
            "yaml" => serde_yaml_ng::from_slice::<List>(bytes)
                .is_ok_and(|list| list.payload.iter().any(|s| !s.trim().is_empty())),
            "text" => std::str::from_utf8(bytes).is_ok_and(|s| {
                let text = s.trim_start_matches('\u{feff}').trim_start();
                !text.starts_with('<')
                    && text
                        .lines()
                        .map(str::trim)
                        .any(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("//"))
            }),
            "mrs" => bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]),
            _ => false,
        };
        if valid {
            Ok(())
        } else {
            Err("The rule set is empty or does not match its declared format".into())
        }
    }

    // Never pass a subscription's path, headers, proxy, update interval or
    // download URL to the live kernel. Only the staged generation is readable.
    pub fn config(&self, path: &str, target: Option<&str>) -> Value {
        let mut value = if self.kind == "inline" {
            json!({"type":"inline","payload":self.payload})
        } else {
            json!({"type":"file","path":path,"interval":0})
        };
        if let Some(target) = target {
            value["health-check"] =
                json!({"enable":false,"url":target,"timeout":5000,"expected-status":"204"});
            for (key, option) in [
                ("filter", &self.filter),
                ("exclude-filter", &self.exclude_filter),
                ("exclude-type", &self.exclude_type),
            ] {
                if let Some(pattern) = option {
                    value[key] = json!(pattern);
                }
            }
            if let Some(fields) = &self.overrides {
                for key in [
                    "additional-prefix",
                    "additional-suffix",
                    "proxy-name",
                    "udp",
                    "tfo",
                    "mptcp",
                    "ip-version",
                ] {
                    if let Some(field) = fields.get(key) {
                        value["override"][key] = field.clone();
                    }
                }
            }
        } else {
            value["behavior"] = json!(self.behavior);
            value["format"] = json!(self.format.as_deref().unwrap_or("yaml"));
        }
        value
    }
}

fn public_ip(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            !(ip.is_private()
                || ip.is_link_local()
                || ip.is_loopback()
                || ip.is_multicast()
                || ip.octets()[0] == 0
                || ip.octets()[0] >= 240
                || (ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1])))
        }
        IpAddr::V6(ip) => {
            !(ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast())
        }
    }
}

pub(super) fn fetch(
    mut url: Url,
    parent: &Url,
    headers: &BTreeMap<String, Value>,
    limit: u64,
) -> Result<(Vec<u8>, Value)> {
    let tls = ureq::native_tls::TlsConnector::new().map_err(|_| "Unable to initialize HTTPS")?;
    let mut send_headers = true;
    for _ in 0..=5 {
        if !matches!(url.scheme(), "http" | "https")
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err("Subscription resources require HTTP or HTTPS URLs".into());
        }
        let same_origin = url.origin() == parent.origin();
        // Check the actual resolved address, including each redirect. Only the
        // origin explicitly entered by the user may point into a local network.
        let agent = ureq::AgentBuilder::new()
            .try_proxy_from_env(false)
            .redirects(0)
            .timeout(Duration::from_secs(30))
            .tls_connector(Arc::new(tls.clone()))
            .resolver(move |addr: &str| {
                Ok(addr
                    .to_socket_addrs()?
                    .filter(|a| same_origin || public_ip(a.ip()))
                    .collect())
            })
            .build();
        let mut request = agent.get(url.as_str()).set("User-Agent", "clash.meta");
        if send_headers {
            for (name, value) in headers {
                if !matches!(
                    name.to_ascii_lowercase().as_str(),
                    "user-agent" | "authorization" | "referer" | "accept"
                ) {
                    continue;
                }
                if let Some(value) = value.as_str().or_else(|| value[0].as_str()) {
                    if value.chars().any(char::is_control) {
                        return Err("Invalid subscription request headers".into());
                    }
                    request = request.set(name, value);
                }
            }
        }
        let response = request.call().map_err(
            |_| "Download failed. Check the subscription URL, network and resource permissions.",
        )?;
        if (300..400).contains(&response.status()) {
            let next = url
                .join(
                    response
                        .header("location")
                        .ok_or("Invalid resource redirect")?,
                )
                .map_err(|_| "Invalid resource redirect")?;
            if url.scheme() == "https" && next.scheme() != "https" {
                return Err("Refused to downgrade to HTTP".into());
            }
            send_headers &= url.origin() == next.origin();
            url = next;
            continue;
        }
        if response.status() != 200 {
            return Err("Unexpected resource response".into());
        }
        let mut usage = Value::Null;
        if let Some(data) = response.header("subscription-userinfo") {
            usage = json!({"Upload":0,"Download":0,"Total":0,"Expire":0});
            for pair in data.split(';') {
                if let Some((key, number)) = pair.split_once('=')
                    && let Some(key) = ["Upload", "Download", "Total", "Expire"]
                        .iter()
                        .find(|k| k.eq_ignore_ascii_case(key.trim()))
                    && let Ok(number) = number.trim().parse::<u64>()
                {
                    usage[*key] = json!(number);
                }
            }
        }
        let mut body = Vec::new();
        response
            .into_reader()
            .take(limit + 1)
            .read_to_end(&mut body)
            .map_err(|_| "Subscription resource download interrupted")?;
        if body.is_empty() || body.len() as u64 > limit {
            return Err("Subscription resource is empty or too large".into());
        }
        return Ok((body, usage));
    }
    Err("Too many subscription resource redirects".into())
}

pub(super) fn document(url: &str, path: &Path) -> Result<Value> {
    let parent = Url::parse(url).map_err(|_| "Invalid subscription URL")?;
    let (bytes, usage) = fetch(parent.clone(), &parent, &BTreeMap::new(), DOCUMENT_LIMIT)?;
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap())
        .map_err(|_| "Unable to create the subscription cache")?;
    temp.write_all(&bytes)
        .map_err(|_| "Unable to write the subscription cache")?;
    temp.persist(path)
        .map_err(|_| "Unable to save the subscription cache")?;
    Ok(usage)
}

pub(super) fn stage<'a>(
    url: &str,
    home: &Path,
    cache: &str,
    providers: impl Iterator<Item = (&'a Provider, String)>,
) -> Result<()> {
    let parent = Url::parse(url).map_err(|_| "Invalid subscription URL")?;
    let folder = home.join(format!("{cache}.resources"));
    let required: Vec<_> = providers.filter(|(p, _)| p.kind == "http").collect();
    if required.is_empty() || required.iter().all(|(_, file)| folder.join(file).is_file()) {
        return Ok(());
    }
    let dir = tempfile::tempdir_in(home)
        .map_err(|_| "Unable to create the subscription resource directory")?;
    // Bound both parallel connections and buffered data while fetching a large
    // subscription. No file is published until all downloads have finished.
    let download = |(provider, file): &(&Provider, String)| -> Result<()> {
        let url = parent
            .join(provider.url.as_deref().ok_or("Missing resource URL")?)
            .map_err(|_| "Invalid subscription resource URL")?;
        let (body, _) = fetch(url, &parent, &provider.header, RESOURCE_LIMIT)
            .map_err(|e| format!("External subscription resource error: {e}"))?;
        if file.starts_with("rules-") {
            provider.validate_rules(&body)?;
        }
        fs::write(dir.path().join(file), body)
            .map_err(|_| "Unable to save the subscription resource".into())
    };
    for batch in required.chunks(4) {
        std::thread::scope(|scope| {
            let tasks: Vec<_> = batch
                .iter()
                .map(|file| scope.spawn(|| download(file)))
                .collect();
            for task in tasks {
                task.join()
                    .map_err(|_| "Subscription resource download stopped unexpectedly")??;
            }
            Ok::<(), String>(())
        })?;
    }
    if folder.exists() {
        // Repair missing cache entries without replacing any committed file.
        for entry in
            fs::read_dir(dir.path()).map_err(|_| "Unable to read subscription resources")?
        {
            let entry = entry.map_err(|_| "Unable to read subscription resources")?;
            let dest = folder.join(entry.file_name());
            if !dest.exists() {
                fs::rename(entry.path(), dest)
                    .map_err(|_| "Unable to restore subscription resources")?;
            }
        }
    } else {
        fs::rename(dir.path(), folder).map_err(|_| "Unable to commit subscription resources")?;
    }
    Ok(())
}
