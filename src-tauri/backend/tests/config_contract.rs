use clash_studio_backend::{
    config::{self, Edits, MAX_BYTES},
    contracts,
    modules::{self, Workspace},
};
use serde_json::{json, Value};

const SOURCE: &str = "proxies: [{name: A, type: socks5}]\nproxy-groups: [{name: Work, type: select, proxies: [A]}]\nrules: ['MATCH,Work']\n";

#[test]
fn shared_desktop_android_contract() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/backend-contract.json"
    ))
    .unwrap();
    for row in fixture["valid"].as_array().unwrap() {
        let config = config::parse_config(row["yaml"].as_str().unwrap()).unwrap();
        assert_eq!(
            config["proxies"].as_array().unwrap().len(),
            row["nodes"].as_u64().unwrap() as usize
        );
        assert_eq!(
            config["proxy-groups"].as_array().unwrap().len(),
            row["groups"].as_u64().unwrap() as usize
        );
        assert_eq!(config["rules"], row["rules"]);
    }
    for row in fixture["invalid"].as_array().unwrap() {
        assert!(config::parse_config(row.as_str().unwrap()).is_err());
    }
    for row in fixture["errors"].as_array().unwrap() {
        let error = contracts::envelope(
            row["status"].as_u64().unwrap() as u16,
            json!("test"),
            Some("test-id"),
        );
        assert_eq!(error["error"]["code"], row["code"]);
        assert_eq!(error["error"]["retryable"], row["retryable"]);
        assert_eq!(error["error"]["operation_id"], "test-id");
    }
}

#[test]
fn parser_rejects_cycles_tags_duplicate_and_non_string_keys() {
    for extra in [
        "x: &x [*x]",
        "x: !!java.net.URL [secret]",
        "x: {a: 1, a: 2}",
        "x: {1: value}",
        "x: {true: value}",
        "x: .inf",
        "x: .nan",
    ] {
        assert!(
            config::parse_config(&format!("proxies: []\n{extra}")).is_err(),
            "{extra}"
        );
    }
}

#[test]
fn parser_budget_is_enforced_and_diagnostics_are_redacted() {
    let deep = format!("proxies: []\nx: {}null{}", "[".repeat(65), "]".repeat(65));
    assert!(config::parse_config(&deep).is_err());
    assert!(config::parse_config(&"x".repeat(MAX_BYTES + 1)).is_err());
    let error = config::parse_config("proxies: [\npassword: secret-token").unwrap_err();
    assert!(!error.contains("secret-token"));
    let bomb = format!(
        "proxies: []\na: &a [{}]\nb: [{}]",
        "0,".repeat(1000),
        "*a,".repeat(300)
    );
    assert!(config::parse_config(&bomb).is_err());
}

#[test]
fn yaml_12_scalars_merge_and_aliases_roundtrip() {
    let config = config::parse_config(
        "proxies: []\nx: &x {enabled: true, word: on}\ny: {<<: *x, word: off}\n",
    )
    .unwrap();
    assert_eq!(config["x"]["word"], "on");
    assert_eq!(config["y"]["word"], "off");
    assert_eq!(config["y"]["enabled"], true);
    assert_eq!(
        config::parse_config(&config::dump_config(&config).unwrap()).unwrap(),
        config
    );
}

#[test]
fn edits_rewrite_references_and_preserve_new_rules_before_match() {
    let edits: Edits = serde_json::from_value(json!({
        "proxy_renames": {"A": "甲"}, "group_overrides": {"Work": {"name": "办公"}},
        "added_rules": ["DOMAIN,test.invalid,A"], "rule_order": ["MATCH,Work"]
    }))
    .unwrap();
    let result = config::compile_config(SOURCE, &edits).unwrap();
    assert_eq!(result["errors"], json!([]));
    assert_eq!(
        result["config"]["rules"],
        json!(["DOMAIN,test.invalid,甲", "MATCH,办公"])
    );
    assert_eq!(
        result["config"]["proxy-groups"][0]["proxies"],
        json!(["甲"])
    );
    assert!(result["config"].get("proxy-providers").is_none());
    assert!(result["config"].get("sub-rules").is_none());
}

#[test]
fn invalid_edits_are_errors_instead_of_panics() {
    let edits: Edits = serde_json::from_value(json!({"new_groups": [{"name": 1}]})).unwrap();
    assert!(config::compile_config(SOURCE, &edits).is_err());
    let edits: Edits =
        serde_json::from_value(json!({"group_overrides": {"Work": {"secret": "ignored?"}}}))
            .unwrap();
    assert!(config::compile_config(SOURCE, &edits).is_err());
    assert!(serde_json::from_value::<Edits>(json!({"unexpected": true})).is_err());
}

#[test]
fn logical_rules_and_no_resolve_keep_targets() {
    let edits: Edits =
        serde_json::from_value(json!({"proxy_renames": {"A": "甲"}, "added_rules": [
            "AND,((DOMAIN,a),(NETWORK,TCP)),A", "IP-CIDR,10.0.0.0/8,A,no-resolve"
        ]}))
        .unwrap();
    let result = config::compile_config(SOURCE, &edits).unwrap();
    assert!(result["config"]["rules"]
        .as_array()
        .unwrap()
        .contains(&json!("AND,((DOMAIN,a),(NETWORK,TCP)),甲")));
    assert!(result["config"]["rules"]
        .as_array()
        .unwrap()
        .contains(&json!("IP-CIDR,10.0.0.0/8,甲,no-resolve")));
    assert!(config::split_rule("AND,((bad),A").is_empty());
}

fn workspace(target: &str) -> Workspace {
    serde_json::from_value(json!({"modules": [{"id": "m", "name": "工作", "target": target,
        "matches": [{"kind": "DOMAIN", "value": "example.org"}]}], "plans": {"p": {"module_ids": ["m"]}}})).unwrap()
}

#[test]
fn strict_modules_reject_direct_dynamic_and_cycle_paths() {
    for groups in [
        json!([{"name":"Work", "type":"select", "proxies":["DIRECT"]}]),
        json!([{"name":"Work", "type":"select", "include-all":true}]),
        json!([{"name":"Work", "type":"select", "proxies":["Other"]}, {"name":"Other", "type":"select", "proxies":["Work"]}]),
    ] {
        let source = config::dump_config(&json!({"proxies":[], "proxy-groups":groups})).unwrap();
        assert!(
            !modules::compose(&source, "p", &workspace("Work")).unwrap()["errors"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
    assert_eq!(
        modules::compose(SOURCE, "p", &workspace("Work")).unwrap()["errors"],
        json!([])
    );
}

#[test]
fn large_group_graph_is_inspected_without_recursive_stack_or_alias_explosion() {
    let mut groups = vec![json!({"name":"g0", "type":"select", "proxies":["A"]})];
    for i in 1..1500 {
        groups.push(json!({"name":format!("g{i}"), "type":"select", "proxies":[format!("g{}", i-1), format!("g{}", i-1)]}));
    }
    let source = config::dump_config(
        &json!({"proxies":[{"name":"A", "type":"socks5"}], "proxy-groups":groups}),
    )
    .unwrap();
    assert_eq!(
        modules::compose(&source, "p", &workspace("g1499")).unwrap()["errors"],
        json!([])
    );
}

#[test]
fn workspace_rejects_missing_and_duplicate_module_references() {
    let mut ws = workspace("Work");
    ws.plans
        .get_mut("p")
        .unwrap()
        .module_ids
        .push("missing".into());
    assert!(ws.validate().is_err());
    let mut ws = workspace("Work");
    ws.modules.push(ws.modules[0].clone());
    assert!(ws.validate().is_err());
}

#[test]
fn network_rules_accept_existing_host_netmask_and_hostmask_forms() {
    for (kind, value, valid) in [
        ("IP-CIDR", "10.0.0.1", true),
        ("IP-CIDR6", "2001:db8::1", true),
        ("IP-CIDR", "10.0.0.1/255.255.255.0", true),
        ("IP-CIDR", "10.0.0.1/0.0.0.255", true),
        ("IP-CIDR", "10.0.0.1/255.0.255.0", false),
        ("IP-CIDR6", "10.0.0.1/8", false),
    ] {
        let mut ws = workspace("Work");
        ws.modules[0].matches[0].kind = kind.into();
        ws.modules[0].matches[0].value = value.into();
        let result = modules::compose(SOURCE, "p", &ws).unwrap();
        assert_eq!(
            result["errors"].as_array().unwrap().is_empty(),
            valid,
            "{value}"
        );
    }
}
