use crate::{
    error::{Error, Result},
    util,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{net::IpAddr, path::Path};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DnsOverride {
    pub enabled: bool,
    pub mode: String,
    pub nameserver: Vec<String>,
    pub fallback: Vec<String>,
    pub bootstrap: Vec<String>,
    pub proxy_nameserver: Vec<String>,
    pub fake_ip_filter: Vec<String>,
}
impl Default for DnsOverride {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: "fake-ip".into(),
            nameserver: vec![
                "https://dns.alidns.com/dns-query".into(),
                "https://1.1.1.1/dns-query".into(),
            ],
            fallback: vec![],
            bootstrap: vec!["223.5.5.5".into(), "1.1.1.1".into()],
            proxy_nameserver: vec![],
            fake_ip_filter: vec!["*.lan".into(), "*.local".into()],
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub allow_lan: bool,
    pub ipv6: bool,
    pub tun_strict_route: bool,
    pub dns_leak_prevention: bool,
    pub lan_auth: bool,
    pub mixed_port: Option<u16>,
    pub dns_override: DnsOverride,
    pub lan_username: String,
    pub lan_password: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            allow_lan: false,
            ipv6: false,
            tun_strict_route: true,
            dns_leak_prevention: false,
            lan_auth: false,
            mixed_port: None,
            dns_override: DnsOverride::default(),
            lan_username: "clashstudio".into(),
            lan_password: util::key(),
        }
    }
}
impl Settings {
    pub fn parse(mut value: Value) -> Result<Self> {
        if value.get("lan_auth").is_none()
            && value["allow_lan"] == true
            && value["lan_password"]
                .as_str()
                .is_some_and(|v| !v.is_empty())
        {
            value["lan_auth"] = json!(true);
        }
        let mut settings: Self = serde_json::from_value(value)?;
        settings.validate()?;
        Ok(settings)
    }
    pub fn load(path: &Path) -> Result<Self> {
        if path.exists() {
            Self::parse(util::read_json(path)?)
        } else {
            let defaults = Self::default();
            util::write_json(path, &defaults)?;
            Ok(defaults)
        }
    }
    pub fn validate(&mut self) -> Result<()> {
        if self.mixed_port.is_some_and(|v| v < 1024) {
            return Err(Error::invalid("代理端口须在 1024–65535 之间"));
        }
        if self.lan_username.len() > 64
            || !self
                .lan_username
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
            || self.lan_password.chars().count() > 128
            || self
                .lan_password
                .chars()
                .any(|c| c.is_control() || c == ':')
        {
            return Err(Error::invalid("代理认证用户名或密码无效"));
        }
        if self.lan_auth && (self.lan_username.is_empty() || self.lan_password.chars().count() < 8)
        {
            return Err(Error::invalid("开启代理认证时需填写用户名及至少 8 位密码"));
        }
        let dns = &mut self.dns_override;
        if !["fake-ip", "redir-host"].contains(&dns.mode.as_str()) {
            return Err(Error::invalid("DNS 模式无效"));
        }
        for (values, limit, bootstrap) in [
            (&mut dns.nameserver, 32, false),
            (&mut dns.fallback, 32, false),
            (&mut dns.proxy_nameserver, 32, false),
            (&mut dns.bootstrap, 16, true),
        ] {
            if values.len() > limit {
                return Err(Error::invalid("DNS 地址数量超出限制"));
            }
            for value in values.iter_mut() {
                *value = value.trim().into();
                if value.is_empty() || value.len() > 512 || value.chars().any(char::is_whitespace) {
                    return Err(Error::invalid("DNS 地址无效"));
                }
                if value.parse::<IpAddr>().is_ok() {
                    continue;
                }
                if bootstrap {
                    return Err(Error::invalid("引导 DNS 请填写 IPv4 或 IPv6 地址"));
                }
                if value == "system" {
                    continue;
                }
                if value.contains("://") {
                    let url = url::Url::parse(value).map_err(|_| Error::invalid("DNS URL 无效"))?;
                    if !["https", "tls", "tcp", "udp", "quic", "h3"].contains(&url.scheme())
                        || url.host_str().is_none()
                        || !url.username().is_empty()
                        || url.password().is_some()
                        || url.port() == Some(0)
                    {
                        return Err(Error::invalid("DNS URL 无效"));
                    }
                } else if value.parse::<std::net::SocketAddr>().is_err() {
                    return Err(Error::invalid("DNS 地址须为 IP、IP:端口或受支持的 DNS URL"));
                }
            }
            let mut seen = std::collections::HashSet::new();
            values.retain(|v| seen.insert(v.clone()));
        }
        if dns.fake_ip_filter.len() > 256 {
            return Err(Error::invalid("Fake-IP 排除项过多"));
        }
        for value in &mut dns.fake_ip_filter {
            *value = value.trim().into();
            if value.is_empty()
                || value.len() > 253
                || value.chars().any(char::is_whitespace)
                || value.contains("://")
                || value.contains(',')
            {
                return Err(Error::invalid("Fake-IP 排除项无效"));
            }
        }
        if dns.enabled && (dns.nameserver.is_empty() || dns.bootstrap.is_empty()) {
            return Err(Error::invalid(
                "开启 DNS 覆写时至少填写一个主 DNS 和一个引导 DNS",
            ));
        }
        Ok(())
    }
}
impl DnsOverride {
    pub fn config(&self) -> Value {
        let mut dns = json!({"enable":true,"enhanced-mode":self.mode,"nameserver":self.nameserver,"default-nameserver":self.bootstrap,"respect-rules":false});
        if self.mode == "fake-ip" {
            dns["fake-ip-range"] = json!("198.18.0.1/16");
            dns["fake-ip-filter-mode"] = json!("blacklist");
            dns["fake-ip-filter"] = json!(self.fake_ip_filter);
        }
        if !self.fallback.is_empty() {
            dns["fallback"] = json!(self.fallback);
        }
        if !self.proxy_nameserver.is_empty() {
            dns["proxy-server-nameserver"] = json!(self.proxy_nameserver);
        }
        dns
    }
}

#[allow(clippy::too_many_arguments)]
pub fn prepare(
    config: &Value,
    settings: &Settings,
    port: u16,
    controller: u16,
    secret: &str,
    mode: &str,
    tun: bool,
    stack: &str,
    linux: bool,
) -> Result<String> {
    let mut config = config.clone();
    let root = config
        .as_object_mut()
        .ok_or_else(|| Error::invalid("配置必须是对象"))?;
    for key in [
        "port",
        "socks-port",
        "redir-port",
        "tproxy-port",
        "listeners",
        "iptables",
        "external-controller-tls",
        "external-controller-pipe",
        "external-controller-unix",
        "external-ui",
        "external-ui-url",
        "external-ui-name",
        "external-controller-cors",
        "authentication",
        "skip-auth-prefixes",
        "lan-allowed-ips",
        "lan-disallowed-ips",
        "interface-name",
        "routing-mark",
    ] {
        root.remove(key);
    }
    let mut dns = if settings.dns_override.enabled {
        settings.dns_override.config()
    } else {
        root.get("dns")
            .filter(|d| d.is_object())
            .cloned()
            .unwrap_or(json!({}))
    };
    dns.as_object_mut().unwrap().remove("listen");
    dns["ipv6"] = json!(settings.ipv6);
    if settings.dns_leak_prevention {
        protect_dns(&mut config, &mut dns);
    }
    config["dns"] = dns;
    for (key,value) in json!({"mixed-port":port,"bind-address":if settings.allow_lan{"*"}else{"127.0.0.1"},"allow-lan":settings.allow_lan,"geo-auto-update":false,"ipv6":settings.ipv6,"mode":mode,"find-process-mode":"always","tun":{"enable":false},"external-controller":format!("127.0.0.1:{controller}"),"secret":secret}).as_object().unwrap(){config[key]=value.clone();}
    if linux {
        let mut profile = config
            .get("profile")
            .filter(|v| v.is_object())
            .cloned()
            .unwrap_or(json!({}));
        profile["store-selected"] = json!(true);
        profile["store-fake-ip"] = json!(true);
        config["profile"] = profile;
    }
    if settings.allow_lan {
        config["lan-allowed-ips"] = json!([
            "127.0.0.0/8",
            "::1/128",
            "10.0.0.0/8",
            "172.16.0.0/12",
            "192.168.0.0/16",
            "100.64.0.0/10",
            "fc00::/7",
            "fe80::/10"
        ]);
        if settings.ipv6 {
            let networks = sysinfo::Networks::new_with_refreshed_list();
            for (name, network) in &networks {
                if name == "ClashStudio" {
                    continue;
                }
                for address in network.ip_networks() {
                    if let std::net::IpAddr::V6(ip) = address.addr {
                        if (32..=128).contains(&address.prefix)
                            && !ip.is_loopback()
                            && !ip.is_unspecified()
                            && !ip.is_unicast_link_local()
                            && !ip.is_unique_local()
                            && !ip.is_multicast()
                        {
                            if let Ok(network) = ipnet::Ipv6Net::new(ip, address.prefix) {
                                config["lan-allowed-ips"]
                                    .as_array_mut()
                                    .unwrap()
                                    .push(json!(network.trunc().to_string()));
                            }
                        }
                    }
                }
            }
        }
        if settings.lan_auth {
            config["authentication"] = json!([format!(
                "{}:{}",
                settings.lan_username, settings.lan_password
            )]);
            config["skip-auth-prefixes"] = json!(["127.0.0.0/8", "::1/128"]);
        }
    }
    if tun {
        config["tun"] = json!({"enable":true,"device":"ClashStudio","stack":stack,"auto-route":true,"strict-route":settings.tun_strict_route,"auto-detect-interface":true,"dns-hijack":["any:53","tcp://any:53"]});
        let dns = config["dns"].as_object_mut().unwrap();
        dns.insert("enable".into(), json!(true));
        for (key, value) in [
            ("enhanced-mode", json!("fake-ip")),
            ("fake-ip-range", json!("198.18.0.1/16")),
            (
                "nameserver",
                json!([
                    "https://dns.alidns.com/dns-query",
                    "https://1.1.1.1/dns-query"
                ]),
            ),
        ] {
            dns.entry(key).or_insert(value);
        }
        if linux {
            dns.insert("fake-ip-range".into(), json!("198.19.0.1/16"));
            if !crate::config::truthy(
                &dns.get("proxy-server-nameserver")
                    .cloned()
                    .unwrap_or(Value::Null),
            ) {
                dns.insert(
                    "proxy-server-nameserver".into(),
                    json!([
                        "https://dns.alidns.com/dns-query",
                        "https://doh.pub/dns-query"
                    ]),
                );
            }
            config["tun"]["auto-redirect"] = json!(true);
            let mut sniffer = config
                .get("sniffer")
                .filter(|v| v.is_object())
                .cloned()
                .unwrap_or(json!({}));
            sniffer["enable"] = json!(true);
            sniffer["parse-pure-ip"] = json!(true);
            sniffer["force-dns-mapping"] = json!(true);
            if !sniffer["sniff"].is_object() {
                sniffer["sniff"] = json!({});
            }
            for (protocol, ports) in [
                ("TLS", json!([443])),
                ("HTTP", json!([80, 8080])),
                ("QUIC", json!([443])),
            ] {
                if !sniffer["sniff"][protocol].is_object() {
                    sniffer["sniff"][protocol] = json!({});
                }
                sniffer["sniff"][protocol]
                    .as_object_mut()
                    .unwrap()
                    .entry("ports")
                    .or_insert(ports);
                sniffer["sniff"][protocol]["override-destination"] = json!(true);
            }
            config["sniffer"] = sniffer;
        }
    }
    crate::config::dump_config(&config).map_err(Into::into)
}
fn protect_dns(config: &mut Value, dns: &mut Value) {
    let mut groups = crate::config::array(&config["proxy-groups"]).to_vec();
    let names = groups
        .iter()
        .chain(crate::config::array(&config["proxies"]))
        .map(|p| p["name"].as_str().unwrap_or(""))
        .collect::<std::collections::HashSet<_>>();
    let mut name = "ClashStudio-DNS".to_owned();
    while names.contains(name.as_str()) {
        name.push_str("-protected");
    }
    groups.push(json!({"name":name,"type":"url-test","include-all":true,"url":"https://www.gstatic.com/generate_204","interval":300,"lazy":true,"exclude-type":"Direct|Compatible|Pass|PassRule|Rematch|Dns","empty-fallback":"REJECT"}));
    config["proxy-groups"] = json!(groups);
    for key in [
        "nameserver-policy",
        "fallback",
        "fallback-filter",
        "proxy-server-nameserver-policy",
        "prefer-h3",
    ] {
        dns.as_object_mut().unwrap().remove(key);
    }
    for (key,value) in json!({"enable":true,"respect-rules":true,"nameserver":[format!("https://1.1.1.1/dns-query#{name}"),format!("https://8.8.8.8/dns-query#{name}")],"default-nameserver":["223.5.5.5"],"proxy-server-nameserver":["https://223.5.5.5/dns-query#DIRECT"],"direct-nameserver":["https://223.5.5.5/dns-query#DIRECT"],"direct-nameserver-follow-policy":false}).as_object().unwrap(){dns[key]=value.clone();}
}
