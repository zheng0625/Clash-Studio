use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

pub const MAX_BYTES: usize = 8 * 1024 * 1024;
const BUILTINS: &[&str] = &[
    "DIRECT",
    "REJECT",
    "REJECT-DROP",
    "PASS",
    "COMPATIBLE",
    "GLOBAL",
];
const GROUP_TYPES: &[&str] = &["select", "url-test", "fallback", "load-balance", "relay"];

pub type Result<T> = std::result::Result<T, String>;

/// YAML is accepted only as JSON-compatible data, with string mapping keys.
/// Unlike Value's string-key deserializer this does not coerce numeric keys.
struct Document(Value);
impl<'de> Deserialize<'de> for Document {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> std::result::Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Document;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("JSON-compatible YAML")
            }
            fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Document, E> {
                Ok(Document(Value::Null))
            }
            fn visit_none<E: serde::de::Error>(self) -> std::result::Result<Document, E> {
                self.visit_unit()
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> std::result::Result<Document, E> {
                Ok(Document(json!(v)))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> std::result::Result<Document, E> {
                Ok(Document(json!(v)))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> std::result::Result<Document, E> {
                Ok(Document(json!(v)))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> std::result::Result<Document, E> {
                serde_json::Number::from_f64(v)
                    .map(|v| Document(Value::Number(v)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> std::result::Result<Document, E> {
                Ok(Document(json!(v)))
            }
            fn visit_string<E: serde::de::Error>(
                self,
                v: String,
            ) -> std::result::Result<Document, E> {
                Ok(Document(json!(v)))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Document, A::Error> {
                let mut result = Vec::new();
                while let Some(Document(value)) = seq.next_element()? {
                    result.push(value);
                }
                Ok(Document(Value::Array(result)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Document, A::Error> {
                let mut result = Map::new();
                while let Some(Document(key)) = map.next_key()? {
                    let key = key
                        .as_str()
                        .ok_or_else(|| serde::de::Error::custom("配置字段名称必须是字符串"))?;
                    if result.contains_key(key) {
                        return Err(serde::de::Error::custom("duplicate key"));
                    }
                    let Document(value) = map.next_value()?;
                    result.insert(key.to_owned(), value);
                }
                Ok(Document(Value::Object(result)))
            }
        }
        de.deserialize_any(Visitor)
    }
}

pub fn parse_config(text: &str) -> Result<Value> {
    if text.len() > MAX_BYTES {
        return Err("配置文件不能超过 8 MB".into());
    }
    // Serde's recursive visitor needs more than the Windows default stack in
    // debug builds even for bounded documents. Set the stack here so every
    // caller (including Tauri worker threads) gets the same parser contract.
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("config-parser".into())
            .stack_size(8 * 1024 * 1024)
            .spawn_scoped(scope, || parse_document(text))
            .map_err(|_| "配置解析线程无法启动".to_owned())?
            .join()
            .map_err(|_| "配置解析未完成".to_owned())?
    })
}

fn parse_document(text: &str) -> Result<Value> {
    let mut options = serde_saphyr::Options::default();
    options.strict_booleans = true; // ruamel.yaml defaults to YAML 1.2.
    options.reject_unsupported_tags = true;
    options.duplicate_keys = serde_saphyr::DuplicateKeyPolicy::Error;
    options.budget = serde_saphyr::budget! { max_depth: 61, max_nodes: 200_000 };
    options.alias_limits = serde_saphyr::alias_limits! { max_total_replayed_events: 200_000, max_replay_stack_depth: 60 };
    let Document(config) = serde_saphyr::from_str_with_options(text, options)
        .map_err(|_| "YAML 解析失败，请检查格式、重复字段或缩进".to_string())?;
    check_budget(&config, 0, &mut 200_000)?;
    let root = config
        .as_object()
        .ok_or("需要 Clash/Mihomo YAML 配置；第一版不支持 Base64 节点链接")?;
    for field in ["proxies", "proxy-groups", "rules"] {
        if root.get(field).is_some_and(|v| !v.is_array()) {
            return Err(format!("{field} 必须是列表"));
        }
    }
    for field in ["proxy-providers", "rule-providers", "sub-rules"] {
        if root.get(field).is_some_and(|v| !v.is_object()) {
            return Err(format!("{field} 必须是对象"));
        }
    }
    for field in ["proxy-providers", "rule-providers"] {
        if let Some(providers) = config[field].as_object() {
            for provider in providers.values() {
                if !provider.is_object() {
                    return Err(format!("{field} 中每一项必须是对象"));
                }
                if provider.get("proxy").is_some_and(|v| !v.is_string()) {
                    return Err(format!("{field} 中的 proxy 必须是策略名称"));
                }
            }
        }
    }
    if !["proxies", "proxy-providers", "proxy-groups"]
        .iter()
        .any(|k| root.contains_key(*k))
    {
        return Err("没有找到节点、代理组或 proxy-providers".into());
    }
    for field in ["proxies", "proxy-groups"] {
        for item in array(&config[field]) {
            if !item.is_object() || item["name"].as_str().is_none_or(|s| s.trim().is_empty()) {
                return Err(format!("{field} 中每一项都需要有效名称"));
            }
            if !item["type"].is_string() {
                return Err(format!("{field} 中每一项都需要 type"));
            }
            if item.get("dialer-proxy").is_some_and(|v| !v.is_string()) {
                return Err("dialer-proxy 必须是策略名称".into());
            }
            if field == "proxy-groups" {
                for key in ["proxies", "use"] {
                    if item.get(key).is_some_and(|v| !string_array(v)) {
                        return Err(format!("代理组的 {key} 必须是名称字符串列表"));
                    }
                }
            }
        }
    }
    if array(&config["rules"]).iter().any(|v| !v.is_string()) {
        return Err("rules 中每一项必须是字符串".into());
    }
    Ok(config)
}

fn check_budget(value: &Value, depth: usize, remaining: &mut usize) -> Result<()> {
    if depth > 60 || *remaining == 0 {
        return Err("配置嵌套过深或 YAML 引用展开过大".into());
    }
    *remaining -= 1;
    match value {
        Value::Array(values) => {
            for v in values {
                check_budget(v, depth + 1, remaining)?;
            }
        }
        Value::Object(values) => {
            for v in values.values() {
                check_budget(v, depth + 1, remaining)?;
            }
        }
        _ => (),
    }
    Ok(())
}

pub fn dump_config(config: &Value) -> Result<String> {
    serde_saphyr::to_string(config).map_err(|_| "配置序列化失败".into())
}
pub(crate) fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or(&[])
}
pub(crate) fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("")
}
pub(crate) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(v) => !v.is_empty(),
        Value::Array(v) => !v.is_empty(),
        Value::Object(v) => !v.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
    }
}
fn string_array(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|v| v.iter().all(Value::is_string))
}
pub(crate) fn unique(values: &mut Vec<String>) {
    let mut seen = HashSet::new();
    values.retain(|v| seen.insert(v.clone()));
}

pub fn split_rule(rule: &str) -> Vec<String> {
    let (mut depth, mut start, mut parts) = (0_i32, 0, Vec::new());
    for (i, ch) in rule.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(rule[start..i].trim().to_owned());
                start = i + 1;
            }
            _ => (),
        }
        if depth < 0 {
            return Vec::new();
        }
    }
    if depth != 0 {
        return Vec::new();
    }
    parts.push(rule[start..].trim().to_owned());
    parts
}
fn policy_index(parts: &[String]) -> usize {
    parts.len()
        - if parts
            .last()
            .is_some_and(|v| v.eq_ignore_ascii_case("no-resolve"))
        {
            2
        } else {
            1
        }
}
pub fn rewrite_rule(rule: &str, names: &HashMap<String, String>) -> String {
    let mut parts = split_rule(rule);
    if parts.len() >= 2 && !parts[0].eq_ignore_ascii_case("SUB-RULE") {
        let i = policy_index(&parts);
        if let Some(name) = names.get(&parts[i]) {
            parts[i] = name.clone();
        }
        return parts.join(",");
    }
    rule.to_owned()
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Edits {
    pub proxy_renames: HashMap<String, String>,
    pub excluded_proxies: Vec<String>,
    pub group_overrides: Map<String, Value>,
    pub deleted_groups: Vec<String>,
    pub new_groups: Vec<Value>,
    pub removed_rules: Vec<String>,
    pub added_rules: Vec<String>,
    pub rule_order: Vec<String>,
    pub ai_routing: Option<AiRouting>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AiRouting {
    pub group: String,
    #[serde(default = "enabled")]
    pub enabled: bool,
}
fn enabled() -> bool {
    true
}

impl Edits {
    pub fn validate(&self) -> Result<()> {
        const ALLOWED: &[&str] = &[
            "name",
            "type",
            "proxies",
            "use",
            "url",
            "interval",
            "tolerance",
            "lazy",
            "strategy",
            "filter",
            "exclude-filter",
            "include-all",
            "include-all-proxies",
            "include-all-providers",
        ];
        for patch in self.group_overrides.values() {
            let patch = patch.as_object().ok_or("代理组修改必须是对象")?;
            if patch.keys().any(|k| !ALLOWED.contains(&k.as_str())) {
                return Err("代理组修改包含不支持的字段".into());
            }
        }
        for (group, required) in self
            .group_overrides
            .values()
            .map(|v| (v, false))
            .chain(self.new_groups.iter().map(|v| (v, true)))
        {
            if !group.is_object() {
                return Err("代理组必须是对象".into());
            }
            for key in [
                "name",
                "type",
                "url",
                "filter",
                "exclude-filter",
                "strategy",
            ] {
                if group.get(key).is_some_and(|v| !v.is_string()) {
                    return Err(format!("{key} 必须是字符串"));
                }
            }
            for key in ["proxies", "use"] {
                if group.get(key).is_some_and(|v| !string_array(v)) {
                    return Err(format!("{key} 必须是字符串列表"));
                }
            }
            if required && (text(&group["name"]).is_empty() || text(&group["type"]).is_empty()) {
                return Err("新增代理组需要名称和类型".into());
            }
        }
        if let Some(ai) = &self.ai_routing {
            if ai.group.is_empty() || ai.group.chars().count() > 200 {
                return Err("AI 代理组名称无效".into());
            }
        }
        Ok(())
    }
}

pub fn compile_config(source: &str, edits: &Edits) -> Result<Value> {
    edits.validate()?;
    let mut config = parse_config(source)?;
    let (mut errors, mut warnings) = (Vec::new(), Vec::new());
    let mut renames = edits.proxy_renames.clone();
    let source_proxies: HashSet<_> = array(&config["proxies"])
        .iter()
        .map(|v| text(&v["name"]).to_owned())
        .collect();
    let source_groups: HashSet<_> = array(&config["proxy-groups"])
        .iter()
        .map(|v| text(&v["name"]).to_owned())
        .collect();
    // Sort only this set-derived warning list; Python's set iteration is unspecified.
    let mut changed: Vec<_> = renames
        .keys()
        .chain(edits.excluded_proxies.iter())
        .cloned()
        .collect();
    changed.sort();
    changed.dedup();
    for name in changed {
        if !source_proxies.contains(&name) {
            warnings.push(format!("原节点「{name}」已不在订阅中；对应修改暂未应用"));
        }
    }
    if let Some(proxies) = config.get_mut("proxies").and_then(Value::as_array_mut) {
        proxies.retain(|p| !edits.excluded_proxies.iter().any(|n| n == text(&p["name"])));
        for proxy in proxies {
            if let Some(name) = renames.get(text(&proxy["name"])) {
                proxy["name"] = json!(name);
            }
        }
    }
    for name in edits.group_overrides.keys() {
        if !source_groups.contains(name) && !edits.deleted_groups.contains(name) {
            errors.push(format!(
                "被修改的代理组「{name}」已从源订阅消失，请清除对应修改或恢复该代理组"
            ));
        }
    }
    let mut groups = Vec::new();
    for original in array(&config["proxy-groups"]) {
        let name = text(&original["name"]);
        if edits.deleted_groups.iter().any(|v| v == name) {
            continue;
        }
        let mut group = original.clone();
        if let Some(patch) = edits.group_overrides.get(name).and_then(Value::as_object) {
            group.as_object_mut().unwrap().extend(patch.clone());
        }
        if text(&group["name"]) != name {
            renames.insert(name.to_owned(), text(&group["name"]).to_owned());
        }
        groups.push(group);
    }
    groups.extend(edits.new_groups.clone());
    for group in &mut groups {
        if let Some(members) = group.get_mut("proxies").and_then(Value::as_array_mut) {
            members.retain(|v| !edits.excluded_proxies.iter().any(|n| n == text(v)));
            for member in members {
                if let Some(name) = renames.get(text(member)) {
                    *member = json!(name);
                }
            }
        }
    }
    config["proxy-groups"] = json!(groups);
    if let Some(proxies) = config.get_mut("proxies").and_then(Value::as_array_mut) {
        for proxy in proxies {
            if let Some(name) = renames.get(text(&proxy["dialer-proxy"])) {
                proxy["dialer-proxy"] = json!(name);
            }
        }
    }
    if let Some(providers) = config
        .get_mut("proxy-providers")
        .and_then(Value::as_object_mut)
    {
        for provider in providers.values_mut() {
            if let Some(name) = renames.get(text(&provider["proxy"])) {
                provider["proxy"] = json!(name);
            }
        }
    }
    let mut available: Vec<String> = array(&config["rules"])
        .iter()
        .map(|v| text(v).to_owned())
        .filter(|r| !edits.removed_rules.contains(r))
        .collect();
    available.extend(edits.added_rules.clone());
    let mut rules: Vec<String> = edits
        .rule_order
        .iter()
        .filter(|r| available.contains(r))
        .cloned()
        .collect();
    unique(&mut rules);
    let remaining: Vec<_> = available
        .into_iter()
        .filter(|r| !rules.contains(r))
        .collect();
    let final_index = rules
        .iter()
        .position(|r| {
            split_rule(r)
                .first()
                .is_some_and(|s| matches!(s.to_uppercase().as_str(), "MATCH" | "FINAL"))
        })
        .unwrap_or(rules.len());
    rules.splice(final_index..final_index, remaining);
    let mut ai_stats = Value::Null;
    if let Some(ai) = edits.ai_routing.as_ref().filter(|ai| ai.enabled) {
        let before = rules.len();
        rules.retain(|r| {
            let p = split_rule(r);
            p.len() < 2 || !managed_match(&p[0], &p[1])
        });
        let overridden = before - rules.len();
        let managed = managed_rules(&ai.group);
        let group = renames.get(&ai.group).unwrap_or(&ai.group);
        ai_stats = json!({"rule_count": managed.len(), "overridden": overridden, "group": group});
        rules.splice(0..0, managed);
        if !groups.iter().any(|g| text(&g["name"]) == group) {
            errors.push("AI 分流的代理组已不存在，请重新选择 AI 分流出口或停用预设".into());
        }
    }
    config["rules"] = json!(rules
        .iter()
        .map(|r| rewrite_rule(r, &renames))
        .collect::<Vec<_>>());
    if let Some(subrules) = config.get_mut("sub-rules").and_then(Value::as_object_mut) {
        for entries in subrules.values_mut() {
            if let Some(entries) = entries.as_array_mut() {
                for rule in entries {
                    if let Some(r) = rule.as_str() {
                        *rule = json!(rewrite_rule(r, &renames));
                    }
                }
            }
        }
    }
    let mut valid = HashSet::new();
    for item in array(&config["proxies"]).iter().chain(groups.iter()) {
        let name = text(&item["name"]);
        if name.trim().is_empty() || name.contains([',', '\r', '\n']) {
            errors.push("节点和代理组名称不能为空，且不能包含逗号或换行".into());
        } else if valid.contains(name) || BUILTINS.contains(&name) {
            errors.push(format!("节点/代理组名称重复或占用内置名称：「{name}」"));
        }
        valid.insert(name.to_owned());
    }
    valid.extend(BUILTINS.iter().map(|s| s.to_string()));
    let mut graph = HashMap::new();
    let mut graph_order = Vec::new();
    for group in &groups {
        let name = text(&group["name"]);
        if !GROUP_TYPES.contains(&text(&group["type"])) {
            errors.push(format!("代理组「{name}」的类型不受支持"));
        }
        let members = array(&group["proxies"]);
        let uses = array(&group["use"]);
        if members.is_empty()
            && uses.is_empty()
            && ![
                "include-all",
                "include-all-proxies",
                "include-all-providers",
            ]
            .iter()
            .any(|k| truthy(&group[k]))
        {
            errors.push(format!("代理组「{name}」没有可用成员"));
        }
        for member in members {
            let member = text(member);
            if !valid.contains(member) {
                errors.push(format!("代理组「{name}」引用了不存在的节点/组「{member}」"));
            }
        }
        for provider in uses {
            let provider = text(provider);
            if config["proxy-providers"].get(provider).is_none() {
                errors.push(format!(
                    "代理组「{name}」引用了不存在的 provider「{provider}」"
                ));
            }
        }
        if ["url-test", "fallback", "load-balance"].contains(&text(&group["type"]))
            && !["http://", "https://"]
                .iter()
                .any(|s| text(&group["url"]).starts_with(s))
        {
            errors.push(format!("代理组「{name}」需要有效的 HTTP 测试 URL"));
        }
        if group
            .get("interval")
            .is_some_and(|v| v.as_u64().is_none_or(|n| n == 0))
        {
            errors.push(format!("代理组「{name}」的检测间隔必须是正整数"));
        }
        graph.insert(
            name.to_owned(),
            members
                .iter()
                .map(|v| text(v).to_owned())
                .collect::<Vec<_>>(),
        );
        graph_order.push(name.to_owned());
    }
    let (mut visiting, mut visited) = (HashSet::new(), HashSet::new());
    for start in graph_order {
        let mut pending = vec![(start, false)];
        while let Some((name, exiting)) = pending.pop() {
            if exiting {
                visiting.remove(&name);
                visited.insert(name);
                continue;
            }
            if visiting.contains(&name) {
                errors.push(format!("代理组存在循环引用，涉及「{name}」"));
                continue;
            }
            if visited.contains(&name) {
                continue;
            }
            if let Some(members) = graph.get(&name) {
                visiting.insert(name.clone());
                pending.push((name, true));
                pending.extend(
                    members
                        .iter()
                        .rev()
                        .filter(|m| graph.contains_key(*m))
                        .map(|m| (m.clone(), false)),
                );
            }
        }
    }
    for proxy in array(&config["proxies"]) {
        if proxy
            .get("dialer-proxy")
            .is_some_and(|v| !valid.contains(text(v)))
        {
            errors.push(format!(
                "节点「{}」的 dialer-proxy 引用不存在",
                text(&proxy["name"])
            ));
        }
    }
    check_rules(
        &config["rules"],
        "规则",
        &config,
        &valid,
        &mut errors,
        &mut warnings,
    );
    if let Some(subrules) = config["sub-rules"].as_object() {
        for (key, entries) in subrules {
            check_rules(
                entries,
                &format!("子规则「{key}」"),
                &config,
                &valid,
                &mut errors,
                &mut warnings,
            );
        }
    }
    if truthy(&config["proxy-providers"]) {
        warnings.push("外部 proxy-providers 会原样保留；第一版不下载或展开其中的节点".into());
    }
    unique(&mut errors);
    unique(&mut warnings);
    Ok(
        json!({"yaml": dump_config(&config)?, "config": config, "errors": errors, "warnings": warnings, "ai_routing": ai_stats}),
    )
}

fn check_rules(
    entries: &Value,
    prefix: &str,
    config: &Value,
    valid: &HashSet<String>,
    errors: &mut Vec<String>,
    warnings: &mut Vec<String>,
) {
    let Some(entries) = entries.as_array() else {
        errors.push(format!("{prefix}必须是列表"));
        return;
    };
    let mut caught_all = false;
    for (i, rule) in entries.iter().enumerate() {
        let n = i + 1;
        let parts = rule.as_str().map(split_rule).unwrap_or_default();
        if parts.len() < 2 || parts.iter().any(String::is_empty) {
            errors.push(format!("{prefix}第 {n} 条格式无效"));
            continue;
        }
        let kind = parts[0].to_uppercase();
        if !["MATCH", "FINAL"].contains(&kind.as_str()) && parts.len() < 3 {
            errors.push(format!("{prefix}第 {n} 条缺少匹配条件或目标"));
            continue;
        }
        if caught_all {
            warnings.push(format!(
                "{prefix}第 {n} 条位于 MATCH/FINAL 后，可能不会命中"
            ));
        }
        if ["MATCH", "FINAL"].contains(&kind.as_str()) {
            caught_all = true;
        }
        if kind == "SUB-RULE" {
            if config["sub-rules"].get(parts.last().unwrap()).is_none() {
                errors.push(format!("{prefix}第 {n} 条引用了不存在的 sub-rule"));
            }
            continue;
        }
        let target = &parts[policy_index(&parts)];
        if !valid.contains(target) {
            errors.push(format!("{prefix}第 {n} 条引用了不存在的目标「{target}」"));
        }
        if kind == "RULE-SET" && config["rule-providers"].get(&parts[1]).is_none() {
            errors.push(format!(
                "{prefix}第 {n} 条引用了不存在的 rule-provider「{}」",
                parts[1]
            ));
        }
    }
}

pub fn catalogue() -> Value {
    serde_json::from_str(include_str!("ai_catalogue.json")).expect("embedded catalogue")
}
fn managed_rules(group: &str) -> Vec<String> {
    let mut result = Vec::new();
    for service in array(&catalogue()["services"]) {
        for rule in array(&service["rules"]) {
            result.push(format!(
                "{},{},{}",
                text(&rule["type"]),
                text(&rule["domain"]),
                group
            ));
        }
    }
    result
}
fn managed_match(kind: &str, domain: &str) -> bool {
    let kind = kind.to_uppercase();
    if !["DOMAIN", "DOMAIN-SUFFIX"].contains(&kind.as_str()) {
        return false;
    }
    let domain = domain.to_lowercase().trim_end_matches('.').to_owned();
    for service in array(&catalogue()["services"]) {
        for rule in array(&service["rules"]) {
            let suffix = text(&rule["domain"]);
            if (text(&rule["type"]) == "DOMAIN-SUFFIX"
                && (domain == suffix || domain.ends_with(&format!(".{suffix}"))))
                || (kind == "DOMAIN" && domain == suffix)
            {
                return true;
            }
        }
    }
    false
}
