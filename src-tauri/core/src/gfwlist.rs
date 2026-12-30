// Convert AutoProxy domain rules locally. No remote text becomes a Mihomo
// action, provider name, path or configuration fragment.
use crate::{Result, Runtime, resources, valid_cache};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use url::Url;
use uuid::Uuid;

const OFFICIAL: &str = "https://raw.githubusercontent.com/gfwlist/gfwlist/master/gfwlist.txt";
const LIMIT: u64 = 4 << 20;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(super) fn is_official(input: &str) -> bool {
    let Ok(url) = Url::parse(input) else {
        return false;
    };
    let path = url.path();
    match url.host_str() {
        Some("raw.githubusercontent.com") => matches!(
            path,
            "/gfwlist/gfwlist/master/gfwlist.txt" | "/gfwlist/gfwlist/master/list.txt"
        ),
        Some(host) if host.ends_with(".jsdelivr.net") => matches!(
            path,
            "/gh/gfwlist/gfwlist/gfwlist.txt"
                | "/gh/gfwlist/gfwlist@master/gfwlist.txt"
                | "/gh/gfwlist/gfwlist/list.txt"
                | "/gh/gfwlist/gfwlist@master/list.txt"
        ),
        _ => false,
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GfwSettings {
    pub enabled: bool,
    pub url: String,
    pub group: String,
    pub interval_hours: u64,
}

impl Default for GfwSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            url: OFFICIAL.into(),
            group: String::new(),
            interval_hours: 6,
        }
    }
}

impl GfwSettings {
    fn validate(&self) -> Result<Url> {
        let url = Url::parse(&self.url).map_err(|_| "Invalid GFWList URL.")?;
        if !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || !(url.scheme() == "https"
                || (url.scheme() == "http"
                    && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
        {
            return Err("Use an HTTPS GFWList URL without credentials.".into());
        }
        if self.group.contains(',')
            || self.group.chars().any(char::is_control)
            || !matches!(self.interval_hours, 1 | 6 | 12 | 24 | 72)
        {
            return Err("Invalid GFWList group or update interval.".into());
        }
        Ok(url)
    }
}

#[derive(Default, PartialEq, Debug)]
struct Domains {
    include: BTreeSet<String>,
    exclude: BTreeSet<String>,
    skipped: usize,
}

// Never broaden a path, regex or partial wildcard to an entire host.
// Host-only URL rules map to exact domains. || and leading dots match suffixes.
fn domain(line: &str) -> Option<String> {
    let line = line.strip_suffix('^').unwrap_or(line);
    let (prefix, host) = if let Some(s) = line.strip_prefix("||").or_else(|| line.strip_prefix('.'))
    {
        ("+.", s)
    } else if let Some(s) = line.strip_prefix("*.") {
        (".", s)
    } else if let Some(s) = line
        .strip_prefix("|https://")
        .or_else(|| line.strip_prefix("|http://"))
    {
        ("", s.strip_suffix('/').unwrap_or(s))
    } else {
        if !line.contains('.') {
            return None;
        }
        ("", line)
    };
    if host.is_empty()
        || host.len() > 253
        || !host.bytes().any(|b| b.is_ascii_alphabetic())
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    Some(format!("{prefix}{}", host.to_ascii_lowercase()))
}

fn parse(bytes: &[u8]) -> Result<Domains> {
    let invalid = "Expected a GFWList AutoProxy list with valid domains.";
    let text = std::str::from_utf8(bytes)
        .map_err(|_| invalid)?
        .trim_start_matches('\u{feff}')
        .trim();
    let decoded;
    let text = if text.starts_with('[') || text.starts_with('!') || text.contains("||") {
        text
    } else {
        let data: Vec<_> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        decoded = STANDARD
            .decode(&data)
            .or_else(|_| STANDARD_NO_PAD.decode(&data))
            .map_err(|_| invalid)?;
        std::str::from_utf8(&decoded)
            .map_err(|_| invalid)?
            .trim_start_matches('\u{feff}')
            .trim()
    };
    if text.starts_with('<')
        || !(text.starts_with("[AutoProxy")
            || text.starts_with("[Adblock")
            || text.lines().any(|s| s.trim().starts_with("||")))
    {
        return Err(invalid.into());
    }
    let mut domains = Domains::default();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(['!', '#', '[']) {
            continue;
        }
        let (list, rule) = match line.strip_prefix("@@") {
            Some(rule) => (&mut domains.exclude, rule),
            None => (&mut domains.include, line),
        };
        if let Some(name) = domain(rule) {
            list.insert(name);
        } else {
            domains.skipped += 1;
        }
        if domains.include.len() + domains.exclude.len() > 100_000 {
            return Err("GFWList has too many domains.".into());
        }
    }
    if domains.include.is_empty() {
        return Err(invalid.into());
    }
    Ok(domains)
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Source {
    settings: GfwSettings,
    pub(super) cache: String,
    updated_at: u64,
    #[serde(skip)]
    domains: Option<Arc<Domains>>,
    #[serde(skip)]
    effective_group: String,
}

fn provider(config: &mut Value, base: &str, domains: &BTreeSet<String>) -> String {
    let mut name = base.to_owned();
    while !config["rule-providers"][&name].is_null() {
        name.push('-');
    }
    config["rule-providers"][&name] =
        json!({"type":"inline","behavior":"domain","payload":domains});
    name
}

fn fallback(rule: &Value) -> bool {
    let mut fields = rule.as_str().unwrap_or_default().split(',').map(str::trim);
    match fields.next() {
        Some("MATCH" | "FINAL") => true,
        Some("GEOIP") => {
            fields.next().is_some_and(|s| s.eq_ignore_ascii_case("CN"))
                && fields.next() == Some("DIRECT")
        }
        _ => false,
    }
}

impl Source {
    pub(super) fn restore(&mut self, home: &Path, direct: &str) {
        if !self.settings.enabled
            && self.cache.is_empty()
            && self.settings.url == OFFICIAL
            && is_official(direct)
        {
            self.settings.url = direct.into();
        }
        if valid_cache(&self.cache) {
            let file = home.join(format!("{}.gfw", self.cache));
            if fs::metadata(&file).is_ok_and(|m| m.len() <= LIMIT)
                && let Ok(bytes) = fs::read(file)
                && let Ok(domains) = parse(&bytes)
            {
                self.domains = Some(Arc::new(domains));
            }
        }
        if self.domains.is_none() {
            self.updated_at = 0;
        }
    }

    fn due(&self, time: u64) -> bool {
        self.settings.enabled
            && (self.domains.is_none()
                || time < self.updated_at
                || time - self.updated_at >= self.settings.interval_hours.saturating_mul(3600))
    }

    pub(super) fn install(&mut self, config: &mut Value) -> Vec<String> {
        self.effective_group.clear();
        let Some(domains) = self.domains.as_ref().filter(|_| self.settings.enabled) else {
            return vec![];
        };
        let groups = config["proxy-groups"].as_array().unwrap();
        self.effective_group = groups
            .iter()
            .find(|g| g["name"] == self.settings.group)
            .unwrap_or(&groups[0])["name"]
            .as_str()
            .unwrap()
            .to_owned();
        let group = &self.effective_group;
        let include = provider(config, "gfwlist", &domains.include);
        let mut providers = vec![include.clone()];
        let rule = if domains.exclude.is_empty() {
            format!("RULE-SET,{include},{group}")
        } else {
            // An exception only cancels this source. It must not force DIRECT.
            let exclude = provider(config, "gfwlist-exceptions", &domains.exclude);
            providers.push(exclude.clone());
            format!("AND,((RULE-SET,{include}),(NOT,((RULE-SET,{exclude})))),{group}")
        };
        let rules = config["rules"].as_array_mut().unwrap();
        let index = rules.iter().position(fallback).unwrap_or(rules.len());
        rules.insert(index, json!(rule));
        providers
    }
}

#[derive(Default)]
pub(super) struct UpdateState {
    busy: bool,
    retry_at: u64,
    error: Option<String>,
}

// Fetch and parse on a worker without holding the core or network guard lock.
pub struct GfwUpdate {
    settings: GfwSettings,
    download: bool,
    content: Option<(Vec<u8>, Domains)>,
}

impl GfwUpdate {
    pub fn fetch(mut self) -> Result<Self> {
        if self.download {
            let url = self.settings.validate()?;
            let (bytes, _) = resources::fetch(url.clone(), &url, &Default::default(), LIMIT)
                .map_err(|_| "GFWList download failed. Check the URL or try another mirror.")?;
            let domains = parse(&bytes)?;
            self.content = Some((bytes, domains));
        }
        Ok(self)
    }
}

impl Runtime {
    pub(super) fn gfw_status(&self) -> Value {
        let g = &self.sources.gfw_list;
        json!({"settings":g.settings,"updatedAt":g.updated_at,"effectiveGroup":g.effective_group,
            "count":g.domains.as_ref().map_or(0,|d|d.include.len()),
            "exceptions":g.domains.as_ref().map_or(0,|d|d.exclude.len()),
            "skipped":g.domains.as_ref().map_or(0,|d|d.skipped),
            "legacy":is_official(&self.sources.features.direct_domains),
            "error":self.gfw_state.error,"updating":self.gfw_state.busy})
    }

    pub fn scheduled_gfw_update(&mut self) -> Option<GfwUpdate> {
        let time = now();
        let g = &self.sources.gfw_list;
        if self.kernel.is_none()
            || self.gfw_state.busy
            || time < self.gfw_state.retry_at
            || !g.due(time)
        {
            return None;
        }
        self.begin_gfw_update(g.settings.clone(), true).ok()
    }

    pub fn begin_gfw_update(&mut self, settings: GfwSettings, refresh: bool) -> Result<GfwUpdate> {
        if self.gfw_state.busy {
            return Err("GFWList is already updating.".into());
        }
        settings.validate()?;
        if settings.enabled && self.kernel.is_none() {
            return Err("Start the core first.".into());
        }
        let old = &self.sources.gfw_list;
        let download = settings.enabled
            && (refresh || settings.url != old.settings.url || old.domains.is_none());
        self.gfw_state.busy = true;
        Ok(GfwUpdate {
            settings,
            download,
            content: None,
        })
    }

    pub fn finish_gfw_update(&mut self, job: Result<GfwUpdate>) -> Result<Value> {
        self.gfw_state = UpdateState::default();
        let result = job.and_then(|update| self.commit_gfw(update));
        if let Err(error) = &result {
            self.gfw_state.error = Some(error.clone());
            self.gfw_state.retry_at = now() + 900;
            self.storage.prune(&self.sources);
        }
        result
    }

    fn commit_gfw(&mut self, update: GfwUpdate) -> Result<Value> {
        if update.download && update.content.is_none() {
            return Err("GFWList download was not completed.".into());
        }
        let mut next = self.sources.clone();
        let source = &mut next.gfw_list;
        let changed_url = source.settings.url != update.settings.url;
        let mut reload = source.settings.enabled != update.settings.enabled
            || (update.settings.enabled && source.settings.group != update.settings.group);
        source.settings = update.settings;
        if source.settings.enabled && self.kernel.is_none() {
            return Err("The core stopped during the GFWList update.".into());
        }
        if let Some((bytes, domains)) = update.content {
            reload |= source.domains.as_deref() != Some(&domains);
            source.cache = Uuid::new_v4().to_string();
            fs::write(
                self.storage.home.join(format!("{}.gfw", source.cache)),
                bytes,
            )
            .map_err(|_| "Unable to save the GFWList cache.")?;
            source.updated_at = now();
            source.domains = Some(Arc::new(domains));
        } else if changed_url {
            source.cache.clear();
            source.updated_at = 0;
            source.domains = None;
        }
        if source.settings.enabled && is_official(&next.features.direct_domains) {
            next.features.direct_domains.clear();
            reload = true;
        }
        if reload && let Some(kernel) = &self.kernel {
            let result = next.apply(kernel);
            return self.commit_sources(next, result);
        }
        if !source.settings.enabled {
            source.effective_group.clear();
        }
        self.storage.save(&next)?;
        self.sources = next;
        self.storage.prune(&self.sources);
        Ok(json!({"status": self.status()}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        thread,
        time::Duration,
    };

    #[test]
    fn parses_plain_and_wrapped_base64_without_broadening_paths() {
        let raw = "[AutoProxy 0.2.9]\r\n! comment\n||Example.org^\n.example.org\n@@||skip.example.org\n|https://host.test/\n*.abc.net\n||bad..host\n/regex/\n||abc.org/path\n|https://site.org/a\n||*,DIRECT";
        let data = STANDARD_NO_PAD.encode(raw);
        let parsed = parse(raw.as_bytes()).unwrap();
        assert_eq!(
            parsed,
            parse(format!("{}\n{}", &data[..20], &data[20..]).as_bytes()).unwrap()
        );
        assert_eq!(
            parsed.include,
            ["+.example.org", ".abc.net", "host.test"]
                .map(String::from)
                .into()
        );
        assert_eq!(parsed.exclude, ["+.skip.example.org".to_string()].into());
        assert_eq!(parsed.skipped, 5);
        for bad in [
            "",
            "<html>\n||foo.bar",
            "[AutoProxy]\n@@||foo.bar",
            "not an AutoProxy file",
            "||bad,REJECT",
        ] {
            assert!(parse(bad.as_bytes()).is_err());
        }
    }

    #[test]
    fn priority_collision_and_missing_policy() {
        let mut source = Source::default();
        source.settings.enabled = true;
        source.settings.group = "Media".into();
        source.domains = Some(Arc::new(parse(b"||example.org").unwrap()));
        source.updated_at = 100;
        assert!(!source.due(100 + 6 * 3600 - 1));
        assert!(source.due(100 + 6 * 3600));
        let mut config = json!({"proxy-groups":[{"name":"Main"}],"rule-providers":{"gfwlist":{"type":"file"}},
            "rules":["RULE-SET,direct-domains,DIRECT","DOMAIN,example.org,Media","GEOIP,CN,DIRECT,no-resolve","MATCH,Main"]});
        assert_eq!(source.install(&mut config), vec!["gfwlist-"]);
        assert_eq!(config["rules"][2], "RULE-SET,gfwlist-,Main");
        assert_eq!(config["rule-providers"]["gfwlist"]["type"], "file");
        assert_eq!(source.settings.group, "Media");
        assert_eq!(source.effective_group, "Main");
        let mut restored =
            json!({"proxy-groups":[{"name":"Main"},{"name":"Media"}],"rules":["MATCH,Main"]});
        source.install(&mut restored);
        assert_eq!(restored["rules"][0], "RULE-SET,gfwlist,Media");
        assert_eq!(source.effective_group, "Media");
    }

    #[test]
    fn migration_is_opt_in_and_validates_the_source() {
        let mut source = Source::default();
        let legacy = "https://gcore.jsdelivr.net/gh/gfwlist/gfwlist/gfwlist.txt";
        source.restore(Path::new("."), legacy);
        assert_eq!(source.settings.url, legacy);
        assert!(!source.due(now()));
        assert!(!source.settings.enabled);
        assert!(!is_official("https://example.com/gfwlist.txt"));
        for url in [
            "file:///etc/hosts",
            "http://example.org/list",
            "https://user:pass@host.test",
        ] {
            source.settings.url = url.into();
            assert!(source.settings.validate().is_err());
        }
    }

    #[test]
    #[ignore = "set MIHOMO_BIN to the prepared binary"]
    fn live_routing_cache_and_update_failure() {
        let path = std::env::var("MIHOMO_BIN").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut r = Runtime::open(dir.path()).unwrap();
        let port = crate::tests::free_port();
        r.sources.settings.mixed_port = port;
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/list", server.local_addr().unwrap());
        let cache = Uuid::new_v4().to_string();
        fs::write(
            r.storage.home.join(format!("{cache}.yaml")),
            r#"
proxies:
  - {name: Test, type: http, server: 127.0.0.1, port: 3128}
proxy-groups:
  - {name: Main, type: select, proxies: [REJECT, Test]}
  - {name: List, type: select, proxies: [REJECT, Test]}
rules:
  - DOMAIN,first.example.test,REJECT
  - MATCH,REJECT
"#,
        )
        .unwrap();
        r.sources.profiles.push(crate::Profile {
            id: 1,
            name: "test".into(),
            url: url.clone(),
            cache,
            ..Default::default()
        });
        r.sources.active = Some(1);
        r.sources.features.direct_domains = OFFICIAL.into();
        let initial = r.start(Path::new(&path)).unwrap();
        assert_eq!(initial["rules"].as_array().unwrap().len(), 2);
        assert_eq!(r.gfw_status()["legacy"], true);
        let worker = thread::spawn(move || {
            for data in [
                STANDARD.encode("||example.test\n@@||skip.example.test"),
                "||example.test\n||second.test\n@@||skip.example.test".into(),
                "<html>unavailable".into(),
            ] {
                let (mut socket, _) = server.accept().unwrap();
                let mut buf = [0; 4096];
                socket.read_exact(&mut buf[..3]).unwrap();
                let _ = socket.read(&mut buf);
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{data}",
                    data.len()
                )
                .unwrap();
            }
        });
        let settings = GfwSettings {
            enabled: true,
            url,
            group: "List".into(),
            ..Default::default()
        };
        let job = r.begin_gfw_update(settings.clone(), false).unwrap();
        assert!(r.begin_gfw_update(settings.clone(), true).is_err());
        let state = r.finish_gfw_update(job.fetch()).unwrap();
        assert_eq!(state["rules"][1]["proxy"], "List");
        assert_eq!(state["status"]["features"]["directDomains"], "");
        assert!(r.scheduled_gfw_update().is_none());
        // All three targets reject locally. The kernel counts which rule matched.
        for host in ["first", "other", "skip"] {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            write!(s,"GET http://{host}.example.test/ HTTP/1.1\r\nHost: {host}.example.test\r\nConnection: close\r\n\r\n").unwrap();
            let _ = s.read(&mut [0; 512]);
        }
        let live = r.kernel.as_ref().unwrap().get("/rules").unwrap();
        for i in 0..3 {
            assert_eq!(live["rules"][i]["extra"]["hitCount"], 1, "{live}");
        }
        r.sources.gfw_list.updated_at = 0;
        let job = r.scheduled_gfw_update().unwrap();
        let refreshed = r.finish_gfw_update(job.fetch()).unwrap();
        assert_eq!(refreshed["status"]["gfwList"]["count"], 2);
        assert!(r.scheduled_gfw_update().is_none());
        r.sources.gfw_list.updated_at = 0;
        let job = r.scheduled_gfw_update().unwrap();
        assert!(r.finish_gfw_update(job.fetch()).is_err());
        worker.join().unwrap();
        assert!(r.scheduled_gfw_update().is_none());
        assert_eq!(r.gfw_status()["count"], 2);
        drop(r);
        let mut r = Runtime::open(dir.path()).unwrap();
        assert_eq!(
            r.start(Path::new(&path)).unwrap()["rules"][1]["proxy"],
            "List"
        );
        assert_eq!(r.gfw_status()["count"], 2);
        let job = r
            .begin_gfw_update(
                GfwSettings {
                    group: "Main".into(),
                    interval_hours: 12,
                    ..settings.clone()
                },
                false,
            )
            .unwrap();
        assert!(!job.download);
        let changed = r.finish_gfw_update(job.fetch()).unwrap();
        assert_eq!(changed["rules"][1]["proxy"], "Main");
        if let Ok(file) = std::env::var("GFWLIST_FIXTURE") {
            let bytes = fs::read(file).unwrap();
            let domains = parse(&bytes).unwrap();
            let mut job = r.begin_gfw_update(settings.clone(), true).unwrap();
            job.content = Some((bytes, domains));
            r.finish_gfw_update(Ok(job)).unwrap();
            eprintln!("{}", r.gfw_status());
        }
        let job = r
            .begin_gfw_update(
                GfwSettings {
                    enabled: false,
                    ..settings
                },
                false,
            )
            .unwrap();
        assert_eq!(
            r.finish_gfw_update(job.fetch()).unwrap()["rules"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }
}
