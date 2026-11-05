use crate::config::{array, dump_config, parse_config, text, truthy, unique, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Match {
    pub kind: String,
    pub value: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Module {
    pub id: String,
    pub name: String,
    pub target: String,
    #[serde(default = "strict")]
    pub strict: bool,
    pub matches: Vec<Match>,
}
fn strict() -> bool {
    true
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Plan {
    pub module_ids: Vec<String>,
    pub default_target: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Workspace {
    pub revision: u64,
    pub modules: Vec<Module>,
    pub plans: HashMap<String, Plan>,
}
impl Default for Workspace {
    fn default() -> Self {
        Self {
            revision: 1,
            modules: vec![],
            plans: HashMap::new(),
        }
    }
}
impl Workspace {
    pub fn validate(&self) -> Result<()> {
        if self.revision == 0 || self.modules.len() > 100 || self.plans.len() > 500 {
            return Err("模块配置超出限制".into());
        }
        let mut ids = HashSet::new();
        for module in &self.modules {
            if module.id.is_empty()
                || module.id.len() > 64
                || !module
                    .id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
            {
                return Err("模块 ID 无效".into());
            }
            if !ids.insert(&module.id) {
                return Err("模块 ID 重复".into());
            }
            if module.name.is_empty()
                || module.name.chars().count() > 100
                || module.target.is_empty()
                || module.target.chars().count() > 200
                || module.matches.is_empty()
                || module.matches.len() > 500
            {
                return Err("模块名称、出口或匹配数量无效".into());
            }
            for rule in &module.matches {
                if ![
                    "DOMAIN",
                    "DOMAIN-SUFFIX",
                    "PROCESS-NAME",
                    "PROCESS-PATH",
                    "IP-CIDR",
                    "IP-CIDR6",
                ]
                .contains(&rule.kind.as_str())
                {
                    return Err("不支持的匹配类型".into());
                }
                if rule.value.trim().is_empty()
                    || rule.value.chars().count() > 1024
                    || rule.value.contains([',', '\r', '\n', '\0'])
                {
                    return Err("匹配值不能为空，且不能包含逗号、换行或空字符".into());
                }
            }
        }
        for plan in self.plans.values() {
            let mut seen = HashSet::new();
            if plan.module_ids.len() > 100 || plan.default_target.chars().count() > 200 {
                return Err("方案超出限制".into());
            }
            for id in &plan.module_ids {
                if !seen.insert(id) || !ids.contains(id) {
                    return Err("方案存在重复或缺失的模块引用".into());
                }
            }
        }
        Ok(())
    }
}

pub fn compose(published: &str, profile_id: &str, workspace: &Workspace) -> Result<Value> {
    workspace.validate()?;
    let mut config = parse_config(published)?;
    let fallback = Plan::default();
    let plan = workspace.plans.get(profile_id).unwrap_or(&fallback);
    let modules: HashMap<_, _> = workspace
        .modules
        .iter()
        .map(|m| (m.id.as_str(), m))
        .collect();
    let groups: HashMap<_, _> = array(&config["proxy-groups"])
        .iter()
        .map(|g| (text(&g["name"]), g))
        .collect();
    let proxies: HashMap<_, _> = array(&config["proxies"])
        .iter()
        .map(|p| (text(&p["name"]), p))
        .collect();
    let valid: HashSet<_> = groups
        .keys()
        .chain(proxies.keys())
        .copied()
        .chain(["DIRECT", "REJECT", "REJECT-DROP"])
        .collect();
    let (mut errors, mut warnings, mut rules, mut origins) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut seen = HashMap::new();
    for id in &plan.module_ids {
        let module = modules[id.as_str()];
        if !valid.contains(module.target.as_str()) {
            errors.push(format!(
                "模块「{}」的出口「{}」不存在",
                module.name, module.target
            ));
        }
        if module.strict {
            let mut reasons = inspect(&module.target, &groups, &proxies, &mut HashSet::new());
            unique(&mut reasons);
            for reason in reasons {
                errors.push(format!("严格模块「{}」：{reason}", module.name));
            }
        }
        for rule in &module.matches {
            let value = rule.value.trim();
            if rule.kind.starts_with("IP-CIDR") {
                let valid =
                    network_is_ipv6(value).is_some_and(|ipv6| ipv6 == (rule.kind == "IP-CIDR6"));
                if !valid {
                    errors.push(format!("模块「{}」有无效网段：{value}", module.name));
                }
            }
            let key = (rule.kind.clone(), value.to_lowercase());
            if let Some(previous) = seen.get(&key) {
                warnings.push(format!(
                    "「{}」与「{previous}」匹配条件重复，先匹配的模块优先",
                    module.name
                ));
            }
            seen.entry(key).or_insert(&module.name);
            let mut generated = format!("{},{},{}", rule.kind, value, module.target);
            if rule.kind.starts_with("IP-CIDR") {
                generated.push_str(",no-resolve");
            }
            rules.push(json!(generated));
            origins
                .push(json!({"module": module.name, "rule": generated, "strict": module.strict}));
        }
    }
    let mut upstream = array(&config["rules"]).to_vec();
    if !plan.default_target.is_empty() {
        if !valid.contains(plan.default_target.as_str()) {
            errors.push("默认出口不存在".into());
        }
        upstream.retain(|r| {
            !["MATCH,", "FINAL,"]
                .iter()
                .any(|prefix| text(r).to_uppercase().starts_with(prefix))
        });
        upstream.push(json!(format!("MATCH,{}", plan.default_target)));
    }
    rules.extend(upstream);
    // Release references before mutating the original config.
    drop(valid);
    drop(groups);
    drop(proxies);
    config["rules"] = json!(rules);
    Ok(
        json!({"config": config, "yaml": dump_config(&config)?, "errors": errors, "warnings": warnings, "module_rules": origins, "workspace_revision": workspace.revision}),
    )
}

// Python's ip_network(strict=False) also accepts a host without a prefix,
// and IPv4 dotted netmasks/hostmasks. Keep these existing workspace formats.
fn network_is_ipv6(value: &str) -> Option<bool> {
    if let Ok(network) = value.parse::<ipnet::IpNet>() {
        return Some(matches!(network, ipnet::IpNet::V6(_)));
    }
    if let Ok(address) = value.parse::<std::net::IpAddr>() {
        return Some(address.is_ipv6());
    }
    let (address, mask) = value.split_once('/')?;
    address.parse::<std::net::Ipv4Addr>().ok()?;
    let mask = u32::from(mask.parse::<std::net::Ipv4Addr>().ok()?);
    let contiguous = |bits: u32| bits == 0 || bits.leading_ones() == bits.count_ones();
    (contiguous(mask) || contiguous(!mask)).then_some(false)
}

fn inspect<'a>(
    target: &'a str,
    groups: &HashMap<&'a str, &'a Value>,
    proxies: &HashMap<&'a str, &'a Value>,
    _visited: &mut HashSet<&'a str>,
) -> Vec<String> {
    enum Frame<'a> {
        Enter(&'a str),
        Exit(&'a str, usize),
    }
    let mut pending = vec![Frame::Enter(target)];
    let mut visiting = HashSet::new();
    let mut memo: HashMap<&str, Vec<String>> = HashMap::new();
    let mut result = Vec::new();
    while let Some(frame) = pending.pop() {
        match frame {
            Frame::Exit(name, offset) => {
                visiting.remove(name);
                let mut reasons: Vec<String> = result.drain(offset..).collect();
                unique(&mut reasons);
                if !reasons.iter().any(|r| r == "策略组循环引用") {
                    memo.insert(name, reasons.clone());
                }
                result.extend(reasons);
            }
            Frame::Enter(name) => {
                if visiting.contains(name) {
                    result.push("策略组循环引用".into());
                    continue;
                }
                if let Some(reasons) = memo.get(name) {
                    result.extend(reasons.clone());
                    continue;
                }
                if ["REJECT", "REJECT-DROP"].contains(&name) {
                    continue;
                }
                if let Some(proxy) = proxies.get(name) {
                    if ["direct", "dns"].contains(&text(&proxy["type"]).to_lowercase().as_str()) {
                        result.push(format!("节点 {name} 提供直连出口"));
                    } else if truthy(&proxy["dialer-proxy"]) {
                        visiting.insert(name);
                        pending.push(Frame::Exit(name, result.len()));
                        pending.push(Frame::Enter(text(&proxy["dialer-proxy"])));
                    }
                } else if let Some(group) = groups.get(name) {
                    if [
                        "use",
                        "include-all",
                        "include-all-providers",
                        "include-all-proxies",
                    ]
                    .iter()
                    .any(|k| truthy(&group[k]))
                    {
                        result.push(format!("组 {name} 含动态成员，严格模式无法完整审查"));
                    } else if array(&group["proxies"]).is_empty() {
                        result.push(format!("组 {name} 没有可审查的成员"));
                    } else {
                        visiting.insert(name);
                        pending.push(Frame::Exit(name, result.len()));
                        pending.extend(
                            array(&group["proxies"])
                                .iter()
                                .rev()
                                .map(|v| Frame::Enter(text(v))),
                        );
                    }
                } else {
                    result.push(format!("不允许的出口 {name}"));
                }
            }
        }
    }
    result
}
