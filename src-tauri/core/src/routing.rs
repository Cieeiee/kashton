//! Only import routing data. Listener, controller, DNS and privileged settings
//! always originate in the desktop configuration.
use crate::{
    Kernel, Profile, Result, api,
    resources::{self, Provider},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    fs,
    sync::Arc,
};

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(super) struct Routing {
    proxies: Vec<Value>,
    proxy_providers: BTreeMap<String, Provider>,
    rule_providers: BTreeMap<String, Provider>,
    sub_rules: BTreeMap<String, Vec<String>>,
    #[serde(skip)]
    owners: BTreeMap<String, String>,
    proxy_groups: Vec<Group>,
    rules: Vec<String>,
}

#[derive(Deserialize)]
struct Group {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    proxies: Vec<String>,
    #[serde(default)]
    interval: Option<u64>,
    #[serde(default)]
    tolerance: Option<u64>,
    #[serde(default)]
    strategy: Option<String>,
    #[serde(default, rename = "disable-udp")]
    disable_udp: bool,
    #[serde(default, rename = "use")]
    providers: Vec<String>,
    #[serde(default, rename = "include-all")]
    include_all: bool,
    #[serde(default, rename = "include-all-providers")]
    include_all_providers: bool,
    #[serde(default, rename = "include-all-proxies")]
    include_all_proxies: bool,
    filter: Option<String>,
    #[serde(rename = "exclude-filter")]
    exclude_filter: Option<String>,
    #[serde(rename = "exclude-type")]
    exclude_type: Option<String>,
}

impl Routing {
    fn parse(bytes: &[u8]) -> Result<Self> {
        // URI lists and base64 feeds are still decoded by Mihomo's provider.
        let text = String::from_utf8_lossy(bytes);
        if !text.contains("proxy-groups") && !text.contains("rules") && !text.contains("-providers")
        {
            return Ok(Self::default());
        }
        // Templates often merge shared HTTP settings into several providers.
        let mut doc: Self = if text.contains("<<:") {
            serde_yaml_ng::from_slice::<serde_yaml_ng::Value>(bytes).and_then(|mut yaml| {
                yaml.apply_merge()?;
                serde_yaml_ng::from_value(yaml)
            })
        } else {
            serde_yaml_ng::from_slice(bytes)
        }
        .map_err(|_| "Unable to parse groups or rules. Check the Clash YAML format.")?;
        if doc.proxy_groups.is_empty()
            && doc.rules.is_empty()
            && doc.proxy_providers.is_empty()
            && doc.rule_providers.is_empty()
            && doc.sub_rules.is_empty()
        {
            return Ok(Self::default());
        }
        let mut names = HashSet::new();
        for (name, p) in &doc.proxy_providers {
            p.validate(name, false)?;
        }
        for (name, p) in &doc.rule_providers {
            p.validate(name, true)?;
        }
        for g in &mut doc.proxy_groups {
            api::segment(&g.name)?;
            if !names.insert(&g.name) || g.name.trim().is_empty() || g.name.contains(',') {
                return Err("Invalid or duplicate subscription group name".into());
            }
            if !matches!(
                g.kind.as_str(),
                "select" | "url-test" | "fallback" | "load-balance"
            ) {
                return Err("Unsupported subscription group type".into());
            }
            if g.include_all || g.include_all_providers {
                g.providers = doc.proxy_providers.keys().cloned().collect();
            }
            if g.include_all || g.include_all_proxies {
                for node in &doc.proxies {
                    if let Some(name) = node["name"].as_str()
                        && !g.proxies.iter().any(|n| n == name)
                    {
                        g.proxies.push(name.into());
                    }
                }
            }
            if g.providers
                .iter()
                .any(|key| !doc.proxy_providers.contains_key(key))
            {
                return Err("A group references an unknown proxy provider".into());
            }
            if g.proxies.is_empty() && g.providers.is_empty() {
                return Err("A group has no nodes or providers".into());
            }
        }
        for name in doc.sub_rules.keys() {
            api::segment(name)?;
        }
        for r in doc
            .rules
            .iter_mut()
            .chain(doc.sub_rules.values_mut().flatten())
        {
            *r = r.trim().to_owned();
            if r.starts_with(',') || !r.contains(',') {
                return Err("Invalid routing rule in subscription".into());
            }
            if r.starts_with("RULE-SET,")
                && !doc
                    .rule_providers
                    .contains_key(r.split(',').nth(1).unwrap_or("").trim())
            {
                return Err("RULE-SET references an undefined rule provider".into());
            }
        }
        let mut checked = HashSet::new();
        doc.check_sub_rules(&doc.rules, &mut Vec::new(), &mut checked)?;
        for rules in doc.sub_rules.values() {
            doc.check_sub_rules(rules, &mut Vec::new(), &mut checked)?;
        }
        Ok(doc)
    }

    fn check_sub_rules<'a>(
        &'a self,
        rules: &'a [String],
        stack: &mut Vec<&'a str>,
        checked: &mut HashSet<&'a str>,
    ) -> Result<()> {
        for rule in rules.iter().filter(|r| r.starts_with("SUB-RULE,")) {
            let name = rule.rsplit(',').next().unwrap_or("").trim();
            if checked.contains(name) {
                continue;
            }
            let nested = self
                .sub_rules
                .get(name)
                .ok_or("SUB-RULE references an undefined sub-rule group")?;
            if stack.len() >= 64 || stack.contains(&name) {
                return Err("Sub-rules contain a cycle or exceed the nesting limit".into());
            }
            stack.push(name);
            self.check_sub_rules(nested, stack, checked)?;
            stack.pop();
            checked.insert(name);
        }
        Ok(())
    }

    pub fn has_rules(&self) -> bool {
        !self.rules.is_empty()
    }

    pub fn primary(&self) -> &str {
        self.proxy_groups.first().map_or("PROXY", |g| &g.name)
    }

    fn selector(&self, name: &str) -> Option<&Group> {
        self.proxy_groups
            .iter()
            .find(|g| g.name == name && g.kind == "select")
    }

    fn allows(&self, group: &str, member: &str) -> bool {
        self.selector(group)
            .is_some_and(|g| g.proxies.iter().any(|n| n == member))
    }

    // Follow nested select groups without inserting new members into them.
    fn path(&self, node: &str) -> Result<Vec<(String, String)>> {
        let mut queue = VecDeque::from([(self.primary(), Vec::new())]);
        let mut seen = HashSet::new();
        while let Some((name, mut path)) = queue.pop_front() {
            if !seen.insert(name) {
                continue;
            }
            let Some(group) = self.selector(name) else {
                continue;
            };
            if group.proxies.iter().any(|n| n == node) {
                path.push((name.into(), node.into()));
                return Ok(path);
            }
            for child in &group.proxies {
                if self.selector(child).is_some() {
                    let mut choices = path.clone();
                    choices.push((name.into(), child.clone()));
                    queue.push_back((child, choices));
                }
            }
        }
        Err("This node is missing from the main group. Select an available group member.".into())
    }

    fn groups(&self, proxies: &Value) -> Value {
        self.proxy_groups
            .iter()
            .map(|g| {
                let actual = &proxies[&g.name];
                json!({"name":g.name,"type":g.kind,"members":g.proxies,"now":actual["now"]})
            })
            .collect()
    }

    fn current<'a>(&'a self, proxies: &'a Value) -> &'a str {
        let mut name = self.primary();
        for _ in 0..=self.proxy_groups.len() {
            let Some(next) = proxies[name]["now"].as_str().filter(|s| !s.is_empty()) else {
                break;
            };
            name = next;
        }
        name
    }
}

pub(super) fn choose(kernel: &Kernel, group: &str, member: &str) -> Result<()> {
    kernel.write(
        "PUT",
        &format!("/proxies/{}", api::segment(group)?),
        json!({"name":member}),
    )
}

impl Profile {
    pub fn prepare(&mut self, kernel: &Kernel) -> Result<()> {
        let path = kernel.home.join(format!("{}.yaml", self.cache));
        if !path.is_file() {
            self.usage = resources::document(&self.url, &path)?;
        }
        if fs::metadata(&path)
            .map_err(|_| "Unable to read the subscription file")?
            .len()
            > 16 << 20
        {
            return Err("Subscription file exceeds 16 MiB".into());
        }
        let data = fs::read(path).map_err(|_| "Unable to read the subscription cache")?;
        let routing = Routing::parse(&data)?;
        resources::stage(
            &self.url,
            &kernel.home,
            &self.cache,
            routing
                .proxy_providers
                .values()
                .enumerate()
                .map(|(i, p)| (p, format!("proxy-{i}")))
                .chain(
                    routing
                        .rule_providers
                        .values()
                        .enumerate()
                        .map(|(i, p)| (p, format!("rules-{i}"))),
                ),
        )?;
        self.routing = Arc::new(routing);
        Ok(())
    }

    fn has_base(&self) -> bool {
        self.routing.proxy_providers.is_empty() || !self.routing.proxies.is_empty()
    }

    fn provider_key(&self, name: &str, active: bool) -> String {
        if active && !name.starts_with("sub-") && name != "default" {
            name.to_owned()
        } else {
            format!("sub-{}-{name}", self.id)
        }
    }

    fn provider_keys(&self, active: bool) -> Vec<String> {
        let mut keys = Vec::new();
        if self.has_base() {
            keys.push(format!("sub-{}", self.id));
        }
        keys.extend(
            self.routing
                .proxy_providers
                .keys()
                .map(|name| self.provider_key(name, active)),
        );
        keys
    }

    pub fn node_provider(&self, name: &str) -> String {
        self.routing
            .owners
            .get(name)
            .cloned()
            .unwrap_or_else(|| format!("sub-{}", self.id))
    }

    pub fn install_providers(&self, config: &mut Value, target: &str, active: bool) {
        if self.has_base() {
            config["proxy-providers"][format!("sub-{}", self.id)] = json!({
                "type":"file","path":format!("./{}.yaml",self.cache),"interval":0,
                "health-check":{"enable":false,"url":target,"timeout":5000,"expected-status":"204"}
            });
        }
        for (i, (name, p)) in self.routing.proxy_providers.iter().enumerate() {
            config["proxy-providers"][self.provider_key(name, active)] = p.config(
                &format!("./{}.resources/proxy-{i}", self.cache),
                Some(target),
            );
        }
    }

    // Use the kernel's final list after filters, overrides and 'use' expansion.
    // Only restore choices still valid in this exact generation.
    pub fn resolve(&mut self, kernel: &Kernel) -> Result<()> {
        if !self.routing.rule_providers.is_empty() {
            let providers = kernel.get("/providers/rules")?;
            for name in self.routing.rule_providers.keys() {
                if providers["providers"][name]["ruleCount"]
                    .as_u64()
                    .unwrap_or_default()
                    == 0
                {
                    return Err(
                        "No valid rules loaded. Check the rule set contents and type.".into(),
                    );
                }
            }
        }
        let mut owners = BTreeMap::new();
        if !self.routing.proxy_providers.is_empty() {
            for key in self.provider_keys(true) {
                let value = kernel.get(&format!("/providers/proxies/{}", api::segment(&key)?))?;
                for proxy in value["proxies"]
                    .as_array()
                    .ok_or("Unable to read proxy providers")?
                {
                    if let Some(name) = proxy["name"].as_str() {
                        owners.entry(name.to_owned()).or_insert_with(|| key.clone());
                    }
                }
            }
        }
        let route = Arc::get_mut(&mut self.routing).ok_or("Unable to sync subscription status")?;
        route.owners = owners;
        if !route.proxy_groups.is_empty() {
            let state = kernel.get("/proxies")?;
            for group in &mut route.proxy_groups {
                let members = state["proxies"][&group.name]["all"]
                    .as_array()
                    .ok_or("Unable to read group members")?;
                group.proxies = members
                    .iter()
                    .filter_map(|n| n.as_str().map(str::to_owned))
                    .collect();
            }
        }
        self.choices
            .retain(|name, member| route.allows(name, member));
        Ok(())
    }

    pub fn snapshot(&self, kernel: &Kernel, active: bool) -> Result<Value> {
        let mut updated = Value::Null;
        let mut nodes = Vec::new();
        let mut names = HashSet::new();
        for key in self.provider_keys(active) {
            let source = kernel.get(&format!("/providers/proxies/{}", api::segment(&key)?))?;
            if updated.is_null() {
                updated = source["updatedAt"].clone();
            }
            let proxies = source["proxies"]
                .as_array()
                .filter(|v| !v.is_empty())
                .ok_or("No usable nodes found. Check providers and filters.")?;
            for proxy in proxies {
                let name = proxy["name"]
                    .as_str()
                    .ok_or("A subscription node has no name")?;
                if !names.insert(name.to_owned()) {
                    continue;
                }
                let delay = proxy["history"]
                    .as_array()
                    .and_then(|h| h.last())
                    .map(|v| &v["delay"]);
                nodes.push(
                    json!({"name":name,"protocol":proxy["type"],"latency":delay,"provider":key}),
                );
            }
        }
        let route = &self.routing;
        Ok(
            json!({"id":self.id,"name":self.name,"url":self.url,"updatedAt":updated,
            "nodes":nodes,"usage":self.usage,"groupCount":route.proxy_groups.len(),"ruleCount":route.rules.len(),
            "providerCount":route.proxy_providers.len(),"ruleProviderNames":route.rule_providers.keys().collect::<Vec<_>>(),
            "subRules":route.sub_rules}),
        )
    }

    pub fn install(&self, config: &mut Value, automatic: bool, target: &str) -> Result<()> {
        let route = &self.routing;
        let keys = self.provider_keys(true);
        let mut groups = Vec::new();
        if route.proxy_groups.is_empty() {
            groups.push(json!({"name":"PROXY","type":"select","use":keys}));
        }
        // Named group members and rule targets must resolve at config load time.
        // Provider-only nodes cannot be referenced by name in a Clash group.
        if !route.proxies.is_empty() {
            config["proxies"] = json!(route.proxies);
        }
        for g in &route.proxy_groups {
            let mut group = json!({"name":g.name,"type":g.kind,"proxies":g.proxies,"disable-udp":g.disable_udp});
            if !g.providers.is_empty() {
                group["use"] = g
                    .providers
                    .iter()
                    .map(|name| json!(self.provider_key(name, true)))
                    .collect();
            }
            for (field, value) in [
                ("filter", &g.filter),
                ("exclude-filter", &g.exclude_filter),
                ("exclude-type", &g.exclude_type),
            ] {
                if let Some(pattern) = value {
                    group[field] = json!(pattern);
                }
            }
            if g.kind != "select" {
                group["url"] = json!(target);
                group["interval"] = json!(g.interval.unwrap_or(300).max(60));
                group["lazy"] = json!(true);
                if let Some(v) = g.tolerance {
                    group["tolerance"] = json!(v);
                }
                if let Some(s) = &g.strategy {
                    group["strategy"] = json!(s);
                }
            }
            groups.push(group);
        }
        if automatic {
            if groups.iter().any(|g| g["name"] == "AUTO")
                || route.proxies.iter().any(|p| p["name"] == "AUTO")
            {
                return Err("The subscription already contains AUTO. Turn off local automatic routing first.".into());
            }
            let root = groups
                .iter_mut()
                .find(|g| g["name"] == route.primary() && g["type"] == "select")
                .ok_or("The main group already routes automatically. Turn off local automatic routing.")?;
            if root["proxies"].is_null() {
                root["proxies"] = json!([]);
            }
            root["proxies"]
                .as_array_mut()
                .unwrap()
                .insert(0, json!("AUTO"));
            groups.push(json!({"name":"AUTO","type":"url-test","use":keys,"url":target,"interval":300,"lazy":true}));
        }
        config["proxy-groups"] = Value::Array(groups);
        if !route.sub_rules.is_empty() {
            config["sub-rules"] = json!(route.sub_rules);
        }
        for (i, (name, provider)) in route.rule_providers.iter().enumerate() {
            config["rule-providers"][name] =
                provider.config(&format!("./{}.resources/rules-{i}", self.cache), None);
        }
        if route.rules.is_empty() {
            config["rules"][3] = json!(format!("MATCH,{}", route.primary()));
        } else {
            config["rules"] = json!(route.rules);
        }
        Ok(())
    }

    pub fn restore(&self, kernel: &Kernel, automatic: bool) -> Result<()> {
        let main = self.routing.primary();
        choose(kernel, "GLOBAL", main)?;
        for (group, member) in &self.choices {
            if group != main || !automatic {
                choose(kernel, group, member)?;
            }
        }
        if automatic {
            choose(kernel, main, "AUTO")?;
        } else if !self.choices.contains_key(main)
            && let Some(node) = &self.selected
        {
            let group = kernel.get(&format!("/proxies/{}", api::segment(main)?))?;
            if group["type"] == "Selector"
                && group["all"]
                    .as_array()
                    .is_some_and(|all| all.iter().any(|v| v == node))
            {
                choose(kernel, main, node)?;
            }
        }
        Ok(())
    }

    pub fn select_group(&mut self, kernel: &Kernel, group: String, member: String) -> Result<()> {
        if !self.routing.allows(&group, &member) {
            return Err("The group or member changed. Refresh and try again.".into());
        }
        choose(kernel, &group, &member)?;
        if group == self.routing.primary() {
            self.selected = None;
        }
        self.choices.insert(group, member);
        Ok(())
    }

    pub fn select_node(&mut self, kernel: Option<&Kernel>, node: String) -> Result<()> {
        if self.routing.proxy_groups.is_empty() {
            if let Some(k) = kernel {
                choose(k, "PROXY", &node)?;
            }
        } else {
            let path = self.routing.path(&node)?;
            for (group, member) in path.into_iter().rev() {
                if let Some(k) = kernel {
                    choose(k, &group, &member)?;
                }
                self.choices.insert(group, member);
            }
        }
        self.selected = Some(node);
        Ok(())
    }

    pub fn groups_snapshot(&self, kernel: &Kernel) -> Result<(Value, String)> {
        if self.routing.proxy_groups.is_empty() {
            return Ok((
                json!([]),
                kernel.get("/proxies/PROXY")?["now"]
                    .as_str()
                    .unwrap_or_default()
                    .into(),
            ));
        }
        let proxies = kernel.get("/proxies")?;
        let proxies = &proxies["proxies"];
        Ok((
            self.routing.groups(proxies),
            self.routing.current(proxies).to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_routes_keep_local_settings_and_group_members() {
        let bytes = br#"
external-controller: 0.0.0.0:9999
allow-lan: true
mixed-port: 7777
tun: {enable: true}
dns: {enable: true}
proxies: [{name: upstream, type: direct}]
proxy-groups:
  - {name: Main, type: select, proxies: [Region, DIRECT]}
  - {name: Region, type: url-test, proxies: [upstream], url: 'https://ignored.example'}
rules: ['DOMAIN,service.example,Main', 'MATCH,DIRECT']
"#;
        let profile = Profile {
            routing: Arc::new(Routing::parse(bytes).unwrap()),
            ..Default::default()
        };
        let mut config = json!({"mixed-port":7890,"allow-lan":false,"tun":{"enable":false}});
        profile.install(&mut config, false, api::TEST_URL).unwrap();
        assert_eq!(config["mixed-port"], 7890);
        assert_eq!(config["allow-lan"], false);
        assert_eq!(config["tun"]["enable"], false);
        assert!(config.get("dns").is_none() && config.get("external-controller").is_none());
        assert_eq!(config["proxy-groups"].as_array().unwrap().len(), 2);
        assert_eq!(
            config["proxy-groups"][0]["proxies"],
            json!(["Region", "DIRECT"])
        );
        assert_eq!(config["proxy-groups"][1]["url"], api::TEST_URL);
        assert_eq!(
            config["rules"],
            json!(["DOMAIN,service.example,Main", "MATCH,DIRECT"])
        );
    }

    #[test]
    fn rejects_unresolved_external_sources_instead_of_silently_dropping_rules() {
        for invalid in [
            "rules: [invalid]",
            "rules: ['RULE-SET,remote,DIRECT']",
            "rules: ['SUB-RULE,(NETWORK,TCP),missing']",
            "sub-rules: {a: ['SUB-RULE,(NETWORK,TCP),b'], b: ['SUB-RULE,(NETWORK,TCP),a']}",
            "proxy-providers: {unsafe: {type: file, path: /etc/passwd}}",
            "rule-providers: {r: {type: http, url: /rules, behavior: classical, format: mrs}}",
            "proxy-groups: [{name: A, type: select, use: [remote]}]",
            "proxy-groups: [{name: A, type: select, proxies: [DIRECT]}, {name: A, type: select, proxies: [DIRECT]}]",
        ] {
            assert!(Routing::parse(invalid.as_bytes()).is_err());
        }
        assert_eq!(
            Routing::parse(b"c3M6Ly9leGFtcGxlCg==")
                .unwrap()
                .proxy_groups
                .len(),
            0
        );
    }
}
