use crate::{
    config::{self, Edits},
    error::{Error, Result},
    geodata::GeoUpdater,
    modules::{self, Workspace},
    monitor::{self, Network, Probe},
    platform,
    runtime::Runtime,
    settings::Settings,
    store::Store,
    util,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    io::Read,
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

struct Job {
    id: String,
    kind: String,
    body: Value,
    epoch: u64,
}
struct Lan {
    config: Value,
    stop: Option<Arc<AtomicBool>>,
    error: String,
}
pub struct Service {
    pub store: Store,
    pub runtime: Arc<Runtime>,
    pub probe: Probe,
    pub geo: Arc<GeoUpdater>,
    network: Network,
    root: PathBuf,
    data: PathBuf,
    pub closing: AtomicBool,
    workspace_lock: Mutex<()>,
    tray_lock: Mutex<()>,
    jobs: Mutex<VecDeque<Value>>,
    queue: mpsc::SyncSender<Job>,
    lan: Mutex<Lan>,
    parent: u32,
    port: u16,
    metrics: Mutex<HashMap<String, VecDeque<f64>>>,
}
pub struct Reply {
    pub status: u16,
    pub bytes: Vec<u8>,
    pub kind: String,
    pub headers: Vec<(String, String)>,
}
impl Reply {
    fn json(status: u16, value: Value) -> Self {
        Self {
            status,
            bytes: serde_json::to_vec(&value).unwrap_or_default(),
            kind: "application/json; charset=utf-8".into(),
            headers: vec![],
        }
    }
}
struct Body<'a>(&'a Value);
impl<'a> Body<'a> {
    fn strict(&self, allowed: &[&str]) -> Result<()> {
        let object = self
            .0
            .as_object()
            .ok_or_else(|| Error::invalid("请求体必须是 JSON 对象"))?;
        if object.keys().any(|k| !allowed.contains(&k.as_str())) {
            return Err(Error::invalid("请求包含不支持的字段"));
        }
        Ok(())
    }
    fn string(&self, key: &str, min: usize, max: usize) -> Result<&'a str> {
        let s = self.0[key]
            .as_str()
            .ok_or_else(|| Error::invalid(format!("{key} 必须是字符串")))?;
        if !(min..=max).contains(&s.chars().count()) {
            return Err(Error::invalid(format!("{key} 长度无效")));
        }
        Ok(s)
    }
    fn optional(&self, key: &str, default: &'a str, max: usize) -> Result<&'a str> {
        if self.0.get(key).is_none() {
            Ok(default)
        } else {
            self.string(key, 0, max)
        }
    }
    fn integer(&self, key: &str, min: i64, max: i64) -> Result<i64> {
        let v = self.0[key]
            .as_i64()
            .ok_or_else(|| Error::invalid(format!("{key} 必须是整数")))?;
        if !(min..=max).contains(&v) {
            return Err(Error::invalid(format!("{key} 超出范围")));
        }
        Ok(v)
    }
    fn boolean(&self, key: &str) -> Result<bool> {
        self.0[key]
            .as_bool()
            .ok_or_else(|| Error::invalid(format!("{key} 必须是布尔值")))
    }
}

impl Service {
    pub fn new(root: &Path, data: &Path, parent: u32, port: u16) -> Result<Arc<Self>> {
        fs::create_dir_all(data)?;
        let root = util::external_path(&root.canonicalize()?);
        let data = util::external_path(&data.canonicalize()?);
        let runtime = Runtime::new(&root, &data)?;
        let (queue, receiver) = mpsc::sync_channel::<Job>(4);
        let saved = util::read_json(&data.join("network.json"))
            .unwrap_or(json!({"enabled":false,"port":8767,"preferred_host":""}));
        let lan_config = if saved["enabled"].is_boolean()
            && saved["port"]
                .as_u64()
                .is_some_and(|p| (1024..=65535).contains(&p))
        {
            saved
        } else {
            json!({"enabled":false,"port":8767,"preferred_host":""})
        };
        let service = Arc::new(Self {
            store: Store::new(&data)?,
            geo: GeoUpdater::new(runtime.clone()),
            probe: Probe::new(runtime.clone()),
            runtime,
            network: Network::default(),
            root,
            data,
            closing: AtomicBool::new(false),
            workspace_lock: Mutex::new(()),
            tray_lock: Mutex::new(()),
            jobs: Mutex::new(VecDeque::new()),
            queue,
            lan: Mutex::new(Lan {
                config: lan_config,
                stop: None,
                error: String::new(),
            }),
            parent,
            port,
            metrics: Mutex::new(HashMap::new()),
        });
        let weak = Arc::downgrade(&service);
        std::thread::Builder::new()
            .name("lifecycle-queue".into())
            .spawn(move || {
                while let Ok(job) = receiver.recv() {
                    let Some(service) = weak.upgrade() else {
                        break;
                    };
                    if service.closing.load(Ordering::SeqCst) {
                        break;
                    }
                    let cancelled = {
                        let mut jobs = service.jobs.lock().unwrap();
                        if let Some(state) = jobs.iter_mut().find(|v| v["operation_id"] == job.id) {
                            if state["cancel_requested"] == true {
                                state["phase"] = json!("cancelled");
                                true
                            } else {
                                state["phase"] = json!("running");
                                state["started_at"] = json!(util::now());
                                false
                            }
                        } else {
                            true
                        }
                    };
                    if cancelled {
                        continue;
                    }
                    let result = if job.kind == "apply" {
                        service.apply(&job.body, job.epoch, &job.id)
                    } else {
                        service.probe.stop();
                        Ok(service.runtime.stop(&job.id))
                    };
                    if let Some(state) = service
                        .jobs
                        .lock()
                        .unwrap()
                        .iter_mut()
                        .find(|v| v["operation_id"] == job.id)
                    {
                        match result {
                            Ok(value) => {
                                state["phase"] = json!("succeeded");
                                state["result"] = value;
                            }
                            Err(error) => {
                                state["phase"] = json!(if state["cancel_requested"] == true {
                                    "cancelled"
                                } else {
                                    "failed"
                                });
                                state["error"] = error.wire(&job.id)["error"].clone();
                                service.failure(&job.id, "lifecycle", &error);
                            }
                        }
                        state["finished_at"] = json!(util::now());
                    };
                }
            })?;
        let weak = Arc::downgrade(&service);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(200));
            let Some(service) = weak.upgrade() else {
                break;
            };
            if service.closing.load(Ordering::SeqCst) {
                break;
            }
            service.runtime.monitor();
            service.probe.idle();
        });
        let weak = Arc::downgrade(&service);
        std::thread::spawn(move || {
            let mut last = Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let Some(service) = weak.upgrade() else {
                    break;
                };
                if service.closing.load(Ordering::SeqCst) {
                    break;
                }
                if last.elapsed() < Duration::from_secs(30) {
                    continue;
                }
                last = Instant::now();
                if let Ok(rows) = service.store.list() {
                    for row in rows {
                        if service.closing.load(Ordering::SeqCst) {
                            break;
                        }
                        if row["enabled"] != 1 || row["source_type"] != "url" {
                            continue;
                        }
                        let minutes = row["interval_minutes"].as_i64().unwrap_or(0);
                        let old = row["refreshed_at"]
                            .as_str()
                            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok());
                        if minutes > 0
                            && old.is_some_and(|at| {
                                (chrono::Utc::now() - at.with_timezone(&chrono::Utc)).num_seconds()
                                    >= minutes * 60
                            })
                        {
                            let _ = service.refresh(
                                row["id"].as_str().unwrap_or(""),
                                row["revision"].as_i64().unwrap_or(0),
                                None,
                            );
                        }
                    }
                }
            }
        });
        let config = service.lan.lock().unwrap().config.clone();
        if config["enabled"] == true {
            match service.start_lan(config["port"].as_u64().unwrap_or(8767) as u16) {
                Ok(stop) => service.lan.lock().unwrap().stop = Some(stop),
                Err(e) => service.lan.lock().unwrap().error = e.message(),
            }
        }
        Ok(service)
    }
    pub fn workspace(&self) -> Result<Workspace> {
        let path = self.data.join("workspace.json");
        if path.is_file() {
            let state: Workspace = serde_json::from_slice(&fs::read(path)?)?;
            state.validate()?;
            Ok(state)
        } else {
            Ok(Workspace::default())
        }
    }
    fn save_workspace(&self, mut value: Value) -> Result<Value> {
        let _guard = self.workspace_lock.lock().unwrap();
        if let Some(modules) = value["modules"].as_array_mut() {
            for module in modules {
                if module.get("id").is_none() {
                    module["id"] = json!(util::key());
                }
            }
        }
        let mut state: Workspace = serde_json::from_value(value)?;
        state.validate()?;
        if state.revision != self.workspace()?.revision {
            return Err(Error::conflict());
        }
        state.revision = state.revision.checked_add(1).ok_or_else(Error::conflict)?;
        util::write_json(&self.data.join("workspace.json"), &state)?;
        Ok(serde_json::to_value(state)?)
    }
    fn profile(&self, id: &str) -> Result<(Value, Value)> {
        let row = self.store.get(id)?;
        let workspace = self.workspace()?;
        let composed = modules::compose(
            row["published"]
                .as_str()
                .ok_or_else(|| Error::invalid("已发布配置无效"))?,
            id,
            &workspace,
        )?;
        Ok((row, composed))
    }
    fn summary(&self, row: &Value) -> Result<Value> {
        let config = config::parse_config(row["source"].as_str().unwrap_or(""))?;
        let mut result = json!({});
        for key in [
            "id",
            "title",
            "source_type",
            "revision",
            "enabled",
            "interval_minutes",
            "created_at",
            "updated_at",
            "refreshed_at",
            "last_error",
        ] {
            result[key] = row[key].clone();
        }
        result["usage"] = monitor::usage(&row["source_headers"]);
        result["source_host"] = json!(if row["source_url"].as_str().unwrap_or("").is_empty() {
            "本地 YAML".into()
        } else {
            url::Url::parse(row["source_url"].as_str().unwrap())
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_default()
        });
        for (field, key) in [
            ("proxies", "proxy_count"),
            ("proxy-groups", "group_count"),
            ("rules", "rule_count"),
        ] {
            result[key] = json!(config::array(&config[field]).len());
        }
        Ok(result)
    }
    fn detail(&self, row: Value) -> Result<Value> {
        let mut result = self.summary(&row)?;
        let source = row["source"].as_str().unwrap_or("");
        let edits: Value = serde_json::from_str(row["edits"].as_str().unwrap_or("{}"))?;
        result["source_url"] = row["source_url"].clone();
        result["source"] = config::parse_config(source)?;
        result["source_yaml"] = json!(source);
        result["edits"] = edits.clone();
        result["preview"] = config::compile_config(source, &serde_json::from_value(edits)?)?;
        result["subscription_path"] =
            json!(format!("/sub/{}", row["token"].as_str().unwrap_or("")));
        Ok(result)
    }
    fn demo(&self) -> Result<String> {
        for path in [
            self.root.join("vendor/examples/demo.yaml"),
            self.root.join("examples/demo.yaml"),
        ] {
            if path.is_file() {
                return Ok(fs::read_to_string(path)?);
            }
        }
        Err(Error::new(503, "示例配置资源缺失，请重新解压完整便携包"))
    }
    fn fetch(&self, url: &str) -> Result<(String, Value)> {
        let parsed = url::Url::parse(url)
            .map_err(|_| Error::new(400, "请输入有效的 HTTP/HTTPS 订阅 URL"))?;
        if !["http", "https"].contains(&parsed.scheme())
            || parsed.host_str().is_none()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
        {
            return Err(Error::new(
                400,
                "请输入有效的 HTTP/HTTPS 订阅 URL，不支持 URL 内嵌用户名密码",
            ));
        }
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(25))
            .connect_timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::limited(5))
            .user_agent("clash-verge/v2.5.8")
            .build()
            .map_err(|_| Error::new(503, "订阅客户端初始化失败"))?;
        let response = client
            .get(parsed)
            .header("Accept", "text/yaml, text/plain, */*")
            .send()
            .map_err(|_| {
                Error::new(
                    502,
                    "订阅拉取失败，请检查地址、网络和代理环境；已保留上次可用配置",
                )
            })?;
        if response.status().as_u16() != 200 {
            return Err(Error::new(
                502,
                format!("订阅下载失败：上游 HTTP {}", response.status().as_u16()),
            ));
        }
        let mut headers = json!({});
        for key in ["subscription-userinfo", "profile-update-interval"] {
            if let Some(value) = response.headers().get(key).and_then(|v| v.to_str().ok()) {
                headers[key] = json!(value);
            }
        }
        let mut bytes = Vec::new();
        response
            .take(config::MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::new(502, "订阅下载中断"))?;
        if bytes.len() > config::MAX_BYTES {
            return Err(Error::new(413, "订阅内容超过 8 MB"));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| Error::new(502, "订阅必须为 UTF-8 编码"))?
            .trim_start_matches('\u{feff}')
            .to_owned();
        if let Ok(config) = config::parse_config(&text) {
            if !config::truthy(&config["proxies"]) && !config::truthy(&config["proxy-providers"]) {
                for group in config::array(&config["proxy-groups"]) {
                    let names =
                        std::iter::once(&group["name"]).chain(config::array(&group["proxies"]));
                    if names.filter_map(Value::as_str).any(|s| {
                        s.contains("下载")
                            && ["clash", "mihomo", "客户端"]
                                .iter()
                                .any(|p| s.to_lowercase().contains(p))
                    }) {
                        return Err(Error::new(502,"上游返回了下载客户端的提示配置，没有提供实际节点，请获取 Clash/Mihomo 专用订阅链接"));
                    }
                }
            }
        }
        Ok((text, headers))
    }
    fn refresh(&self, id: &str, revision: i64, replacement: Option<&str>) -> Result<Value> {
        let row = self.store.get(id)?;
        if row["revision"] != revision {
            return Err(Error::conflict());
        }
        let attempt = (|| {
            let (source, headers) = match row["source_type"].as_str().unwrap_or("") {
                "url" => self.fetch(row["source_url"].as_str().unwrap_or(""))?,
                "demo" => (
                    self.demo()?,
                    serde_json::from_str(row["source_headers"].as_str().unwrap_or("{}"))?,
                ),
                _ => {
                    let source = replacement
                        .ok_or_else(|| Error::new(400, "本地文件订阅需要重新上传 YAML 文件"))?;
                    (
                        source.into(),
                        serde_json::from_str(row["source_headers"].as_str().unwrap_or("{}"))?,
                    )
                }
            };
            let result = config::compile_config(
                &source,
                &serde_json::from_str(row["edits"].as_str().unwrap_or("{}"))?,
            )?;
            Ok::<_, Error>((source, headers, result))
        })();
        match attempt {
            Ok((source, headers, result)) => {
                let mut values = json!({"source":source,"source_headers":headers.to_string(),"refreshed_at":util::stamp()});
                let conflict = !config::array(&result["errors"]).is_empty();
                if conflict {
                    values["last_error"] = json!(format!(
                        "更新产生冲突，继续提供上一份可用配置。{}",
                        config::array(&result["errors"])
                            .iter()
                            .take(3)
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("；")
                    ));
                } else {
                    values["published"] = result["yaml"].clone();
                    values["last_error"] = json!("");
                }
                self.store.update(
                    id,
                    revision,
                    &values,
                    if conflict {
                        None
                    } else {
                        Some("刷新源订阅")
                    },
                )?;
                self.detail(self.store.get(id)?)
            }
            Err(error) => {
                self.store.update(
                    id,
                    revision,
                    &json!({"last_error":error.message(),"refreshed_at":util::stamp()}),
                    None,
                )?;
                Err(Error::new(400, error.message()))
            }
        }
    }
    fn settings_payload(&self) -> Result<Value> {
        Ok(
            json!({"settings":self.runtime.settings(),"lan_addresses":monitor::network_addresses(),"core_version":self.runtime.status()["core_version"],"geodata":self.geo.status()}),
        )
    }
    fn settings_save(&self, body: Value) -> Result<Value> {
        let settings = Settings::parse(body)?;
        self.probe.stop();
        let old = self.runtime.settings();
        let active = self.runtime.active();
        let (composed, row) = self.runtime.current_inputs();
        {
            let _guard = self.runtime.lifecycle.lock().unwrap();
            util::write_json(&self.data.join("client-settings.json"), &settings)?;
            *self.runtime.preferences.lock().unwrap() = settings.clone();
        }
        if !active.is_null() {
            let result = self.runtime.apply(
                composed,
                row,
                settings
                    .mixed_port
                    .unwrap_or(active["mixed_port"].as_u64().unwrap_or(17890) as u16),
                active["tun"] == true,
                active["tun_stack"].as_str().unwrap_or("mixed"),
                None,
                self.runtime.cancel.load(Ordering::SeqCst),
                "settings",
                || Ok(()),
            );
            if let Err(error) = result {
                util::write_json(&self.data.join("client-settings.json"), &old)?;
                *self.runtime.preferences.lock().unwrap() = old;
                return Err(error);
            }
        }
        self.settings_payload()
    }
    fn apply(&self, value: &Value, epoch: u64, id: &str) -> Result<Value> {
        let body = Body(value);
        body.strict(&[
            "profile_id",
            "profile_revision",
            "workspace_revision",
            "mixed_port",
            "tun",
            "tun_stack",
            "proxy_mode",
        ])?;
        let profile = body.string("profile_id", 1, 128)?;
        let revision = body.integer("profile_revision", 1, i64::MAX)?;
        let workspace_revision = body.integer("workspace_revision", 1, i64::MAX)?;
        let port = if value.get("mixed_port").is_some() {
            body.integer("mixed_port", 1024, 65535)? as u16
        } else {
            17890
        };
        let stack = body.optional("tun_stack", "mixed", 20)?;
        if !["mixed", "system", "gvisor"].contains(&stack) {
            return Err(Error::invalid("TUN 协议栈无效"));
        }
        let mode = if value["proxy_mode"].is_null() {
            None
        } else {
            Some(body.string("proxy_mode", 1, 10)?)
        };
        if mode.is_some_and(|m| !["system", "tun", "manual"].contains(&m)) {
            return Err(Error::invalid("接管模式无效"));
        }
        let tun = if let Some(mode) = mode {
            mode == "tun"
        } else {
            value
                .get("tun")
                .map(|_| body.boolean("tun"))
                .transpose()?
                .unwrap_or(false)
        };
        self.probe.stop();
        if self.geo.busy() {
            return Err(Error::new(
                409,
                "GeoData 更新中，请等待完成或取消后再启动内核",
            ));
        }
        let (row, composed) = self.profile(profile)?;
        if row["revision"] != revision || composed["workspace_revision"] != workspace_revision {
            return Err(Error::conflict());
        }
        if row["last_error"].as_str().is_some_and(|s| !s.is_empty()) {
            return Err(Error::invalid(
                "订阅存在未处理的更新冲突，请在配置编辑器中处理后再应用",
            ));
        }
        self.runtime
            .apply(composed, row, port, tun, stack, mode, epoch, id, || {
                if self.geo.busy()
                    || self.store.get(profile)?["revision"] != revision
                    || self.workspace()?.revision != workspace_revision as u64
                {
                    return Err(Error::conflict());
                }
                Ok(())
            })
    }
    fn change_mode(&self, mode: &str, stack: &str) -> Result<Value> {
        if !["system", "tun", "manual"].contains(&mode)
            || !["mixed", "system", "gvisor"].contains(&stack)
        {
            return Err(Error::invalid("接管模式或协议栈无效"));
        }
        self.probe.stop();
        let active = self.runtime.active();
        if active.is_null() {
            return Err(Error::new(409, "请先启动内核"));
        }
        let (composed, row) = self.runtime.current_inputs();
        self.runtime.apply(
            composed,
            row,
            active["mixed_port"].as_u64().unwrap_or(17890) as u16,
            mode == "tun",
            stack,
            Some(mode),
            self.runtime.cancel.load(Ordering::SeqCst),
            "mode",
            || Ok(()),
        )
    }
    fn submit(&self, kind: &str, body: Value, epoch: u64) -> Result<Value> {
        let key = util::key();
        let job = json!({"operation_id":key,"kind":kind,"phase":"queued","accepted_at":util::now(),"cancel_requested":false});
        let mut jobs = self.jobs.lock().unwrap();
        if jobs
            .iter()
            .filter(|v| ["queued", "running"].contains(&v["phase"].as_str().unwrap_or("")))
            .count()
            >= 4
        {
            return Err(Error::new(429, "操作队列已满，请稍后重试"));
        }
        while jobs.len() >= 64 {
            if let Some(index) = jobs
                .iter()
                .position(|v| !["queued", "running"].contains(&v["phase"].as_str().unwrap_or("")))
            {
                jobs.remove(index);
            } else {
                break;
            }
        }
        jobs.push_back(job.clone());
        if self
            .queue
            .try_send(Job {
                id: key.clone(),
                kind: kind.into(),
                body,
                epoch,
            })
            .is_err()
        {
            jobs.retain(|v| v["operation_id"] != key);
            return Err(Error::new(429, "操作队列已满"));
        }
        Ok(job)
    }
    fn cancel_applies(&self) {
        self.runtime.cancel();
        self.probe.cancel();
        for job in self.jobs.lock().unwrap().iter_mut() {
            if job["kind"] == "apply"
                && ["queued", "running"].contains(&job["phase"].as_str().unwrap_or(""))
            {
                job["cancel_requested"] = json!(true);
            }
        }
    }
    fn tray_context(&self) -> Value {
        util::read_json(&self.data.join("tray-context.json")).unwrap_or(
            json!({"profile_id":"","proxy_mode":"system","tun_stack":"mixed","mixed_port":17890}),
        )
    }
    fn tray_state(&self) -> Value {
        let status = self.runtime.status();
        let context = self.tray_context();
        let capabilities = platform::info()["capabilities"].clone();
        let running = status["running"] == true;
        json!({"enabled":running&&(status["proxy"]["owned"]==true||status["tun"]["enabled"]==true||capabilities["system_proxy"]!=true),"running":running,"proxy_mode":if status["tun"]["enabled"]==true{"tun"}else if status["proxy"]["owned"]==true{"system"}else{context["proxy_mode"].as_str().unwrap_or("system")},"capabilities":capabilities,"context_configured":self.data.join("tray-context.json").exists(),"profile_id":context["profile_id"],"tun_stack":context["tun_stack"],"routing_mode":status["routing_mode"],"can_start":running||context["profile_id"].as_str().is_some_and(|id|self.store.get(id).is_ok())})
    }
    fn tray_action(&self, action: &str) -> Result<Value> {
        let _guard = self.tray_lock.lock().unwrap();
        let mut context = self.tray_context();
        match action {
            "rule" | "global" | "direct" => {
                self.runtime.change_routing(action)?;
            }
            "system" | "tun" => {
                if self.runtime.alive() {
                    self.change_mode(action, context["tun_stack"].as_str().unwrap_or("mixed"))?;
                }
                context["proxy_mode"] = json!(action);
                util::write_json(&self.data.join("tray-context.json"), &context)?;
            }
            "toggle" => {
                if self.tray_state()["enabled"] == true {
                    self.cancel_applies();
                    self.probe.stop();
                    self.runtime.stop("tray");
                } else if self.runtime.alive() {
                    self.change_mode(
                        context["proxy_mode"].as_str().unwrap_or("system"),
                        context["tun_stack"].as_str().unwrap_or("mixed"),
                    )?;
                } else {
                    let id = context["profile_id"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| Error::new(409, "请先在主窗口选择订阅配置"))?;
                    let row = self.store.get(id)?;
                    let mode = if context["proxy_mode"] == "tun" {
                        "tun"
                    } else if platform::info()["capabilities"]["system_proxy"] == true {
                        "system"
                    } else {
                        "manual"
                    };
                    self.apply(&json!({"profile_id":id,"profile_revision":row["revision"],"workspace_revision":self.workspace()?.revision,"mixed_port":self.runtime.settings().mixed_port.unwrap_or(context["mixed_port"].as_u64().unwrap_or(17890)as u16),"proxy_mode":mode,"tun_stack":context["tun_stack"].as_str().unwrap_or("mixed")}),self.runtime.cancel.load(Ordering::SeqCst),"tray")?;
                }
            }
            _ => return Err(Error::invalid("托盘操作无效")),
        }
        Ok(self.tray_state())
    }
    pub fn route(
        self: &Arc<Self>,
        method: &str,
        path: &str,
        body: Value,
        id: &str,
        ticket: u64,
        epoch: u64,
    ) -> Result<Reply> {
        let url = url::Url::parse(&format!("http://localhost{path}"))
            .map_err(|_| Error::invalid("接口 URL 无效"))?;
        let query: HashMap<String, String> = url.query_pairs().into_owned().collect();
        let segments = url
            .path()
            .trim_start_matches('/')
            .split('/')
            .map(util::decode)
            .collect::<Result<Vec<_>>>()?;
        let parts = segments.iter().map(String::as_str).collect::<Vec<_>>();
        let b = Body(&body);
        let mut status = 200;
        if self.closing.load(Ordering::SeqCst)
            && !["GET", "HEAD"].contains(&method)
            && !["/api/client/prepare-exit", "/api/shutdown"].contains(&url.path())
        {
            return Err(Error::new(503, "软件正在退出"));
        }
        let value = match (method, parts.as_slice()) {
            ("GET", ["api", "health"]) => {
                json!({"app":"clash-studio","status":"ok","version":"1.4.0","mode":"local","pid":std::process::id(),"instance":self.instance(),"data_dir":self.data,"backend":"rust"})
            }
            ("GET", ["api", "client", "info"]) => {
                json!({"app":"clash-studio","version":"1.4.0","platform":platform::info()["id"],"desktop":self.parent!=0,"platform_info":platform::info(),"paths":self.paths(),"instance":self.instance(),"backend":"rust"})
            }
            ("GET", ["api", "client", "platform"]) => {
                let mut value = platform::info();
                value["schema_version"] = json!(1);
                value["paths"] = self.paths();
                value
            }
            ("POST", ["api", "client", "prepare-exit"]) => {
                self.closing.store(true, Ordering::SeqCst);
                self.cancel_applies();
                self.runtime.proxy.restore()?
            }
            ("POST", ["api", "shutdown"]) => {
                self.closing.store(true, Ordering::SeqCst);
                self.cancel_applies();
                json!({"status":"stopping"})
            }
            ("GET", ["api", "presets", "ai"]) => config::catalogue(),
            ("GET", ["api", "subscriptions"]) => json!(self
                .store
                .list()?
                .iter()
                .map(|r| self.summary(r))
                .collect::<Result<Vec<_>>>()?),
            ("POST", ["api", "subscriptions"]) => {
                b.strict(&["title", "source_type", "source_url", "yaml"])?;
                let title = b.string("title", 1, 100)?.trim();
                if title.is_empty() {
                    return Err(Error::new(400, "请输入订阅名称"));
                }
                let kind = b.string("source_type", 1, 10)?;
                let url = b.optional("source_url", "", 8192)?.trim();
                let (source, headers) = match kind {
                    "url" => self.fetch(url)?,
                    "demo" => (self.demo()?, json!({})),
                    "file" => (b.optional("yaml", "", config::MAX_BYTES)?.into(), json!({})),
                    _ => return Err(Error::invalid("订阅来源类型无效")),
                };
                let edits = Edits::default();
                let result = config::compile_config(&source, &edits)?;
                if !config::array(&result["errors"]).is_empty() {
                    return Err(Error::fields(
                        422,
                        json!({"message":"原配置未通过基础校验","errors":result["errors"]}),
                    ));
                }
                let key = self.store.create(
                    title,
                    kind,
                    if kind == "url" { url } else { "" },
                    &source,
                    &serde_json::to_value(edits)?,
                    result["yaml"].as_str().unwrap(),
                    &headers,
                )?;
                status = 201;
                self.detail(self.store.get(&key)?)?
            }
            ("GET", ["api", "subscriptions", key]) => self.detail(self.store.get(key)?)?,
            ("POST", ["api", "subscriptions", key, "preview"]) => {
                b.strict(&["revision", "edits"])?;
                let row = self.store.get(key)?;
                if row["revision"] != b.integer("revision", 1, i64::MAX)? {
                    return Err(Error::conflict());
                }
                config::compile_config(
                    row["source"].as_str().unwrap(),
                    &serde_json::from_value(body["edits"].clone())?,
                )?
            }
            ("PUT", ["api", "subscriptions", key, "edits"]) => {
                b.strict(&["revision", "edits"])?;
                let revision = b.integer("revision", 1, i64::MAX)?;
                let row = self.store.get(key)?;
                let edits: Edits = serde_json::from_value(body["edits"].clone())?;
                let result = config::compile_config(row["source"].as_str().unwrap(), &edits)?;
                if !config::array(&result["errors"]).is_empty() {
                    return Err(Error::fields(
                        422,
                        json!({"message":"请先解决配置错误再保存","errors":result["errors"]}),
                    ));
                }
                self.store.update(key,revision,&json!({"edits":serde_json::to_string(&edits)?,"published":result["yaml"],"last_error":""}),Some("保存可视化修改"))?;
                self.detail(self.store.get(key)?)?
            }
            ("POST", ["api", "subscriptions", key, "refresh"]) => {
                b.strict(&["revision", "yaml"])?;
                let replacement = if body["yaml"].is_null() {
                    None
                } else {
                    Some(b.string("yaml", 0, config::MAX_BYTES)?)
                };
                self.refresh(key, b.integer("revision", 1, i64::MAX)?, replacement)?
            }
            ("PATCH", ["api", "subscriptions", key]) => {
                b.strict(&["revision", "title", "enabled", "interval_minutes"])?;
                let title = b.string("title", 1, 100)?.trim();
                if title.is_empty() {
                    return Err(Error::new(400, "请输入订阅名称"));
                }
                self.store.get(key)?;
                self.store.update(key,b.integer("revision",1,i64::MAX)?,&json!({"title":title,"enabled":b.boolean("enabled")?,"interval_minutes":b.integer("interval_minutes",0,10080)?}),None)?;
                self.detail(self.store.get(key)?)?
            }
            ("POST", ["api", "subscriptions", key, "rotate-token"]) => {
                b.strict(&["revision"])?;
                self.store.get(key)?;
                self.store.update(
                    key,
                    b.integer("revision", 1, i64::MAX)?,
                    &json!({"token":util::key()}),
                    None,
                )?;
                self.detail(self.store.get(key)?)?
            }
            ("DELETE", ["api", "subscriptions", key]) => {
                self.store.get(key)?;
                let revision = query
                    .get("revision")
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| Error::invalid("缺少修订号"))?;
                self.store.delete(key, revision)?;
                json!({"deleted":true})
            }
            ("GET", ["api", "subscriptions", key, "history"]) => json!(self.store.history(key)?),
            ("GET", ["api", "subscriptions", key, "history", history]) => {
                let row = self.store.historical(
                    key,
                    history
                        .parse()
                        .map_err(|_| Error::invalid("历史版本无效"))?,
                )?;
                json!({"id":row["id"],"label":row["label"],"yaml":row["yaml"],"created_at":row["created_at"]})
            }
            ("POST", ["api", "subscriptions", key, "history", history, "restore"]) => {
                b.strict(&["revision"])?;
                let row = self.store.historical(
                    key,
                    history
                        .parse()
                        .map_err(|_| Error::invalid("历史版本无效"))?,
                )?;
                let result = config::compile_config(
                    row["source"].as_str().unwrap(),
                    &serde_json::from_str(row["edits"].as_str().unwrap())?,
                )?;
                if !config::array(&result["errors"]).is_empty() {
                    return Err(Error::invalid("历史版本未通过当前校验"));
                }
                self.store.update(key,b.integer("revision",1,i64::MAX)?,&json!({"source":row["source"],"edits":row["edits"],"published":result["yaml"],"last_error":""}),Some(&format!("恢复历史版本 #{history}")))?;
                self.detail(self.store.get(key)?)?
            }
            ("POST", ["api", "subscriptions", key, "ai-preset"]) => {
                b.strict(&["revision", "edits", "outlet"])?;
                let row = self.store.get(key)?;
                if row["revision"] != b.integer("revision", 1, i64::MAX)? {
                    return Err(Error::conflict());
                }
                ai_draft(
                    row["source"].as_str().unwrap(),
                    body["edits"].clone(),
                    b.string("outlet", 1, 200)?,
                )?
            }
            ("GET", ["api", "client", "workspace"]) => serde_json::to_value(self.workspace()?)?,
            ("PUT", ["api", "client", "workspace"]) => self.save_workspace(body.clone())?,
            ("GET", ["api", "client", "preview", key]) => {
                let (row, mut composed) = self.profile(key)?;
                composed["profile_revision"] = row["revision"].clone();
                composed["published_conflict"] =
                    json!(row["last_error"].as_str().is_some_and(|s| !s.is_empty()));
                composed
            }
            ("GET", ["api", "client", "settings"]) => self.settings_payload()?,
            ("PUT", ["api", "client", "settings"]) => self.settings_save(body.clone())?,
            ("GET", ["api", "client", "runtime"]) => self.runtime.status(),
            ("POST", ["api", "client", "runtime", "apply"]) => {
                if query.get("background").is_some_and(|v| v == "true") {
                    status = 202;
                    self.submit("apply", body.clone(), epoch)?
                } else {
                    self.apply(&body, epoch, id)?
                }
            }
            ("POST", ["api", "client", "runtime", "stop"]) => {
                self.cancel_applies();
                if query.get("background").is_some_and(|v| v == "true") {
                    status = 202;
                    self.submit("stop", json!({}), epoch)?
                } else {
                    self.probe.stop();
                    self.runtime.stop(id)
                }
            }
            ("PUT", ["api", "client", "runtime", "mode"]) => {
                b.strict(&["mode", "stack"])?;
                self.change_mode(b.string("mode", 1, 10)?, b.optional("stack", "mixed", 20)?)?
            }
            ("PUT", ["api", "client", "runtime", "tun"]) => {
                b.strict(&["enabled", "stack"])?;
                self.change_mode(
                    if b.boolean("enabled")? {
                        "tun"
                    } else {
                        "manual"
                    },
                    b.optional("stack", "mixed", 20)?,
                )?
            }
            ("PUT", ["api", "client", "runtime", "routing-mode"]) => {
                b.strict(&["mode"])?;
                self.runtime.change_routing(b.string("mode", 1, 10)?)?
            }
            ("POST", ["api", "client", "runtime", "elevate"]) => {
                b.strict(&[])?;
                self.runtime.elevation.lock().unwrap().ensure()?;
                self.runtime.status()
            }
            ("PUT", ["api", "client", "runtime", "system-proxy"]) => {
                b.strict(&["enabled"])?;
                let _guard = self.runtime.lifecycle.lock().unwrap();
                if b.boolean("enabled")? {
                    let active = self.runtime.active();
                    if active.is_null() {
                        return Err(Error::new(409, "请先启动内核"));
                    }
                    self.runtime
                        .proxy
                        .enable(active["mixed_port"].as_u64().unwrap_or(17890) as u16)?;
                } else {
                    let result = self.runtime.proxy.restore()?;
                    if self.runtime.proxy.has_backup() && result["restored"] != true {
                        return Err(Error::new(409, "系统代理恢复未确认"));
                    }
                }
                self.runtime.status()
            }
            ("GET", ["api", "client", "runtime", "proxies"]) => {
                self.runtime
                    .request("GET", "/proxies", None, Duration::from_secs(8))?
            }
            ("GET", ["api", "client", "proxy-catalog"]) => {
                let key = query
                    .get("profile_id")
                    .ok_or_else(|| Error::invalid("缺少订阅 ID"))?;
                self.proxy_catalog(key)?
            }
            ("PUT", ["api", "client", "proxy-selection"]) => {
                b.strict(&[
                    "profile_id",
                    "profile_revision",
                    "workspace_revision",
                    "group",
                    "name",
                ])?;
                self.selection(
                    b.string("profile_id", 1, 128)?,
                    b.integer("profile_revision", 1, i64::MAX)?,
                    b.integer("workspace_revision", 1, i64::MAX)?,
                    b.string("group", 1, 200)?,
                    b.string("name", 1, 200)?,
                )?
            }
            ("PUT", ["api", "client", "runtime", "proxies", rest @ ..]) => {
                b.strict(&["name"])?;
                let active = self.runtime.active();
                if active.is_null() {
                    return Err(Error::new(409, "内核未启动"));
                }
                self.selection(
                    active["profile_id"].as_str().unwrap(),
                    active["revision"].as_i64().unwrap(),
                    active["workspace_revision"].as_i64().unwrap(),
                    &rest.join("/"),
                    b.string("name", 1, 200)?,
                )?
            }
            ("GET", ["api", "client", "runtime", "connections"]) => self.runtime.connections()?,
            ("DELETE", ["api", "client", "runtime", "connections", key]) => {
                self.runtime.request(
                    "DELETE",
                    &format!("/connections/{}", util::segment(key)),
                    None,
                    Duration::from_secs(8),
                )?;
                self.runtime.invalidate();
                json!({"closed":true})
            }
            ("GET", ["api", "client", "network", "traffic"]) => self.runtime.traffic()?,
            ("GET", ["api", "client", "network", "ip"]) => self.network.lookup(
                &self.runtime,
                query.get("route").map(String::as_str).unwrap_or("system"),
                query.get("refresh").is_some_and(|v| v == "true"),
            )?,
            ("GET", ["api", "client", "network", "dns-summary"]) => {
                let _guard = self.runtime.lifecycle.lock().unwrap();
                let active = self.runtime.active();
                let (mut value, source, profile, hash) = if !active.is_null() {
                    (
                        monitor::dns_summary(&config::parse_config(&fs::read_to_string(
                            self.runtime.directory.join("active.yaml"),
                        )?)?),
                        "runtime",
                        active["profile_id"].clone(),
                        active["hash"].clone(),
                    )
                } else if let Some(profile) = query.get("profile_id").filter(|s| !s.is_empty()) {
                    let (row, composed) = self.profile(profile)?;
                    let payload = self.runtime.prepared(
                        &composed,
                        self.runtime.settings().mixed_port.unwrap_or(17890),
                        query.get("tun").is_some_and(|v| v == "true"),
                        "mixed",
                    )?;
                    (
                        monitor::dns_summary(&config::parse_config(&payload)?),
                        "selected",
                        row["id"].clone(),
                        json!(&util::hash(&payload)[..12]),
                    )
                } else {
                    (
                        json!({"status":"unavailable","nameservers":[]}),
                        "selected",
                        json!(""),
                        json!(""),
                    )
                };
                value["source"] = json!(source);
                value["profile_id"] = profile;
                value["config_hash"] = hash;
                value
            }
            ("GET", ["api", "client", "resources", "memory"]) => {
                crate::memory::memory(&self.runtime, self.parent)
            }
            ("GET", ["api", "client", "geodata"]) => self.geo.status(),
            ("POST", ["api", "client", "geodata", "update"]) => {
                self.probe.stop();
                self.geo.start()?
            }
            ("POST", ["api", "client", "geodata", "cancel"]) => self.geo.cancel(),
            ("POST", ["api", "client", "probe", "prepare"]) => {
                b.strict(&["profile_id"])?;
                self.probe.check(ticket)?;
                let (_, composed) = self.profile(b.string("profile_id", 1, 128)?)?;
                self.probe.ensure(&composed["config"], ticket)?;
                json!({"ready":true})
            }
            ("POST", ["api", "client", "probe", "stop"]) => {
                self.probe.stop();
                json!({"stopped":true})
            }
            ("POST", ["api", "client", "runtime", "delay"]) => {
                b.strict(&[
                    "name",
                    "endpoint",
                    "timeout_ms",
                    "profile_id",
                    "profile_revision",
                    "workspace_revision",
                ])?;
                let name = b.string("name", 1, 200)?;
                let endpoint = b.optional("endpoint", "cloudflare", 20)?;
                let timeout = if body.get("timeout_ms").is_some() {
                    b.integer("timeout_ms", 1000, 10000)? as u64
                } else {
                    5000
                };
                self.probe.check(ticket)?;
                let mut runtime = self.runtime.clone();
                if let Some(profile) = body["profile_id"].as_str() {
                    let (row, composed) = self.profile(profile)?;
                    if body["profile_revision"] != row["revision"]
                        || body["workspace_revision"] != composed["workspace_revision"]
                    {
                        return Err(Error::conflict());
                    }
                    let active = self.runtime.active();
                    if active["profile_id"] != profile
                        || active["revision"] != row["revision"]
                        || active["workspace_revision"] != composed["workspace_revision"]
                    {
                        runtime = self.probe.ensure(&composed["config"], ticket)?;
                    }
                }
                self.probe
                    .measure(&runtime, name, endpoint, timeout, ticket)?
            }
            ("GET", ["api", "client", "tray"]) => self.tray_state(),
            ("PUT", ["api", "client", "tray", "context"]) => {
                b.strict(&["profile_id", "proxy_mode", "tun_stack", "mixed_port"])?;
                let profile = b.optional("profile_id", "", 128)?;
                if !profile.is_empty() {
                    self.store.get(profile)?;
                }
                let mode = b.optional("proxy_mode", "system", 10)?;
                let stack = b.optional("tun_stack", "mixed", 20)?;
                if !["system", "tun"].contains(&mode)
                    || !["mixed", "system", "gvisor"].contains(&stack)
                {
                    return Err(Error::invalid("托盘上下文无效"));
                }
                let port = if body.get("mixed_port").is_some() {
                    b.integer("mixed_port", 1024, 65535)?
                } else {
                    17890
                };
                let _guard = self.tray_lock.lock().unwrap();
                util::write_json(
                    &self.data.join("tray-context.json"),
                    &json!({"profile_id":profile,"proxy_mode":mode,"tun_stack":stack,"mixed_port":port}),
                )?;
                json!({"saved":true})
            }
            ("POST", ["api", "client", "tray", "action"]) => {
                b.strict(&["action"])?;
                self.tray_action(b.string("action", 1, 10)?)?
            }
            ("GET", ["api", "client", "operations", key]) => self.job(key)?,
            ("DELETE", ["api", "client", "operations", key]) => {
                let mut jobs = self.jobs.lock().unwrap();
                let state = jobs
                    .iter_mut()
                    .find(|v| v["operation_id"] == *key)
                    .ok_or_else(|| Error::new(404, "操作记录不存在或已过期"))?;
                if ["queued", "running"].contains(&state["phase"].as_str().unwrap_or("")) {
                    state["cancel_requested"] = json!(true);
                    if state["phase"] == "running" {
                        self.runtime.cancel();
                        self.probe.cancel();
                    }
                }
                state.clone()
            }
            ("GET", ["api", "client", "diagnostics"]) => {
                let jobs = self.jobs.lock().unwrap();
                let metrics = self.metrics.lock().unwrap();
                let latency = metrics
                    .iter()
                    .map(|(k, v)| {
                        let mut sorted = v.iter().copied().collect::<Vec<_>>();
                        sorted.sort_by(f64::total_cmp);
                        let p = |q: f64| {
                            if sorted.is_empty() {
                                Value::Null
                            } else {
                                json!(sorted[((sorted.len() - 1) as f64 * q) as usize])
                            }
                        };
                        (
                            k.clone(),
                            json!({"count":sorted.len(),"p50":p(0.5),"p95":p(0.95)}),
                        )
                    })
                    .collect::<serde_json::Map<_, _>>();
                json!({"schema_version":1,"sampled_at":util::now(),"operation":self.runtime.status()["operation"],"composition_cache":{"entries":0,"bytes":0},"operations":{"queued":jobs.iter().filter(|v|v["phase"]=="queued").count(),"running":jobs.iter().filter(|v|v["phase"]=="running").count(),"retained":jobs.len(),"queue_wait_ms":{"p50":null,"p95":null}},"request_ms":latency})
            }
            ("GET", ["api", "network"]) => self.network_status(),
            ("PUT", ["api", "network"]) => self.update_network(&body)?,
            ("GET" | "HEAD", ["sub", token]) => return self.subscription(token, method == "HEAD"),
            ("GET" | "HEAD", _) if !url.path().starts_with("/api/") => {
                return self.static_file(url.path(), method == "HEAD")
            }
            _ => return Err(Error::new(404, "接口不存在")),
        };
        Ok(Reply::json(status, value))
    }
    fn paths(&self) -> Value {
        json!({"resources":self.root,"data":self.data,"runtime":self.runtime.directory})
    }
    fn instance(&self) -> String {
        let identity = if self.data == self.root.join("data") {
            self.root.to_string_lossy().to_string()
        } else {
            format!("{}|{}", self.root.display(), self.data.display())
        };
        util::hash(if cfg!(windows) {
            identity.to_lowercase()
        } else {
            identity
        })[..16]
            .into()
    }
    fn job(&self, key: &str) -> Result<Value> {
        self.jobs
            .lock()
            .unwrap()
            .iter()
            .find(|v| v["operation_id"] == key)
            .cloned()
            .ok_or_else(|| Error::new(404, "操作记录不存在或已过期"))
    }
    fn proxy_catalog(&self, key: &str) -> Result<Value> {
        let (row, composed) = self.profile(key)?;
        let active = self.runtime.active();
        let live = active["profile_id"] == key
            && active["revision"] == row["revision"]
            && active["workspace_revision"] == composed["workspace_revision"];
        let mut value = if live {
            json!({"proxies":self.runtime.request("GET","/proxies",None,Duration::from_secs(8))?["proxies"],"has_providers":false})
        } else {
            self.probe.read_catalog(&composed["config"])
        };
        if !live {
            if let Some(choices) = self.runtime.selections(key)?.as_object() {
                for (group, name) in choices {
                    if value["proxies"][group]["type"] == "Selector"
                        && config::array(&value["proxies"][group]["all"]).contains(name)
                    {
                        value["proxies"][group]["now"] = name.clone();
                    }
                }
            }
        }
        value["live"] = json!(live);
        value["profile_revision"] = row["revision"].clone();
        value["workspace_revision"] = composed["workspace_revision"].clone();
        value["key"] = json!(format!(
            "{key}:{}:{}:{}:{live}",
            row["revision"],
            composed["workspace_revision"],
            self.runtime.settings().ipv6
        ));
        Ok(value)
    }
    fn selection(
        &self,
        profile: &str,
        revision: i64,
        workspace: i64,
        group: &str,
        name: &str,
    ) -> Result<Value> {
        let _guard = self.runtime.lifecycle.lock().unwrap();
        let catalog = self.proxy_catalog(profile)?;
        if catalog["profile_revision"] != revision || catalog["workspace_revision"] != workspace {
            return Err(Error::conflict());
        }
        let item = &catalog["proxies"][group];
        if item["type"] != "Selector" || !config::array(&item["all"]).contains(&json!(name)) {
            return Err(Error::invalid("只能选择手动策略组中的有效节点"));
        }
        let live = catalog["live"] == true;
        if live {
            self.runtime.request(
                "PUT",
                &format!("/proxies/{}", util::segment(group)),
                Some(&json!({"name":name})),
                Duration::from_secs(8),
            )?;
        }
        if let Err(error) = self.runtime.save_selection(profile, group, name) {
            if live && item["now"].is_string() {
                let _ = self.runtime.request(
                    "PUT",
                    &format!("/proxies/{}", util::segment(group)),
                    Some(&json!({"name":item["now"]})),
                    Duration::from_secs(8),
                );
            }
            return Err(error);
        }
        self.runtime.invalidate();
        Ok(json!({"selected":true,"live":live,"group":group,"name":name}))
    }
    fn subscription(&self, token: &str, head: bool) -> Result<Reply> {
        let row = self.store.token(token)?;
        let text = row["published"].as_str().unwrap_or("");
        let mut headers = vec![(
            "Content-Disposition".into(),
            "inline; filename=\"clash-studio.yaml\"".into(),
        )];
        let metadata: Value = serde_json::from_str(row["source_headers"].as_str().unwrap_or("{}"))?;
        for key in ["subscription-userinfo", "profile-update-interval"] {
            if let Some(value) = metadata[key]
                .as_str()
                .filter(|s| s.is_ascii() && !s.contains(['\r', '\n']))
            {
                headers.push((key.into(), value.into()));
            }
        }
        if head {
            headers.push(("Content-Length".into(), text.len().to_string()));
        }
        Ok(Reply {
            status: 200,
            bytes: if head {
                vec![]
            } else {
                text.as_bytes().to_vec()
            },
            kind: "text/yaml; charset=utf-8".into(),
            headers,
        })
    }
    fn static_file(&self, path: &str, head: bool) -> Result<Reply> {
        let relative = if path == "/" {
            "index.html"
        } else {
            path.trim_start_matches('/')
        };
        if relative.contains(['\\', '\0'])
            || relative.split('/').any(|s| s == "..")
            || (!relative.starts_with("assets/") && relative != "index.html")
        {
            return Err(Error::new(404, "资源不存在"));
        }
        let root = self.root.join("frontend/dist");
        let file = root.join(relative);
        let canonical = file
            .canonicalize()
            .map_err(|_| Error::new(503, "请先构建 frontend"))?;
        if !canonical.starts_with(root.canonicalize()?) {
            return Err(Error::new(403, "不允许的资源路径"));
        }
        let kind = match file.extension().and_then(|s| s.to_str()).unwrap_or("") {
            "html" => "text/html; charset=utf-8",
            "js" => "application/javascript; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "svg" => "image/svg+xml",
            "png" => "image/png",
            "woff2" => "font/woff2",
            _ => "application/octet-stream",
        };
        Ok(Reply {
            status: 200,
            bytes: if head { vec![] } else { fs::read(canonical)? },
            kind: kind.into(),
            headers: vec![],
        })
    }
    fn failure(&self, id: &str, source: &str, error: &Error) {
        let path = self.data.join("backend-errors.log");
        if fs::metadata(&path).is_ok_and(|m| m.len() > 1024 * 1024) {
            let _ = fs::rename(&path, path.with_extension("log.1"));
        }
        use std::io::Write;
        if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(
                file,
                "{}",
                json!({"at":util::stamp(),"operation_id":id,"source":source,"status":error.status,"code":error.wire(id)["error"]["code"]})
            );
        }
    }
    fn network_status(&self) -> Value {
        let addresses = monitor::lan_addresses();
        let state = self.lan.lock().unwrap();
        let selected = state.config["preferred_host"]
            .as_str()
            .filter(|h| addresses.iter().any(|a| a == h))
            .map(str::to_owned)
            .unwrap_or_else(|| addresses.first().cloned().unwrap_or_default());
        let running = state
            .stop
            .as_ref()
            .is_some_and(|s| !s.load(Ordering::SeqCst));
        json!({"enabled":state.config["enabled"],"port":state.config["port"],"selected_host":selected,"addresses":addresses.iter().enumerate().map(|(i,a)|json!({"address":a,"preferred":i==0})).collect::<Vec<_>>(),"running":running,"base_url":if running&&!selected.is_empty(){format!("http://{selected}:{}",state.config["port"])}else{String::new()},"error":state.error})
    }
    fn update_network(self: &Arc<Self>, body: &Value) -> Result<Value> {
        let b = Body(body);
        b.strict(&["enabled", "port", "selected_host"])?;
        let enabled = b.boolean("enabled")?;
        let port = b.integer("port", 1024, 65535)? as u16;
        let host = b.optional("selected_host", "", 50)?;
        if enabled && port == self.port {
            return Err(Error::new(400, "局域网订阅端口不能与本机管理端口相同"));
        }
        if !host.is_empty() && !monitor::lan_addresses().iter().any(|a| a == host) {
            return Err(Error::invalid("所选地址已不在本机网卡上，请刷新地址列表"));
        }
        let mut state = self.lan.lock().unwrap();
        let replacement = if enabled && (state.stop.is_none() || state.config["port"] != port) {
            Some(self.start_lan(port)?)
        } else {
            None
        };
        let config = json!({"enabled":enabled,"port":port,"preferred_host":host});
        if let Err(error) = util::write_json(&self.data.join("network.json"), &config) {
            if let Some(stop) = replacement {
                stop.store(true, Ordering::SeqCst);
            }
            return Err(error);
        }
        if !enabled || replacement.is_some() {
            if let Some(stop) = state.stop.take() {
                stop.store(true, Ordering::SeqCst);
            }
        }
        if let Some(stop) = replacement {
            state.stop = Some(stop);
        }
        state.config = config;
        state.error.clear();
        drop(state);
        Ok(self.network_status())
    }
    fn start_lan(self: &Arc<Self>, port: u16) -> Result<Arc<AtomicBool>> {
        let listener = TcpListener::bind(("0.0.0.0", port))
            .map_err(|_| Error::new(409, "局域网端口无法监听，请检查占用或选择其他端口"))?;
        let server = tiny_http::Server::from_listener(listener, None)
            .map_err(|_| Error::new(503, "局域网服务启动失败"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let weak = Arc::downgrade(self);
        std::thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                let Some(service) = weak.upgrade() else {
                    break;
                };
                if service.closing.load(Ordering::SeqCst) {
                    break;
                }
                if let Ok(Some(request)) = server.recv_timeout(Duration::from_millis(100)) {
                    let result = (|| {
                        let peer = request.remote_addr().map(|a| a.ip());
                        let allowed = matches!(peer,Some(std::net::IpAddr::V4(ip))if ip.is_private()||ip.is_loopback());
                        if !allowed {
                            return Err(Error::new(403, "仅允许局域网设备访问"));
                        }
                        let host = header(&request, "Host").unwrap_or_default();
                        let host = host.split(':').next().unwrap_or("");
                        if !["127.0.0.1", "localhost"].contains(&host)
                            && !monitor::lan_addresses().iter().any(|a| a == host)
                        {
                            return Err(Error::new(400, "无效的局域网服务地址"));
                        }
                        if !["GET", "HEAD"].contains(&request.method().as_str()) {
                            return Err(Error::new(405, "只允许订阅读取"));
                        }
                        let path = request.url().split('?').next().unwrap_or("");
                        let token = path
                            .strip_prefix("/sub/")
                            .filter(|s| !s.contains('/'))
                            .ok_or_else(|| Error::new(404, "接口不存在"))?;
                        service.subscription(token, request.method().as_str() == "HEAD")
                    })();
                    let reply = result.unwrap_or_else(|e| Reply::json(e.status, e.wire("lan")));
                    respond(request, reply, "lan");
                }
            }
        });
        Ok(stop)
    }
    pub fn close(&self) {
        self.closing.store(true, Ordering::SeqCst);
        self.cancel_applies();
        self.geo.cancel();
        if let Some(stop) = self.lan.lock().unwrap().stop.take() {
            stop.store(true, Ordering::SeqCst);
        }
        self.probe.stop();
        self.runtime.cleanup();
    }
}

fn ai_draft(source: &str, edits: Value, outlet: &str) -> Result<Value> {
    let mut edits: Edits = serde_json::from_value(edits)?;
    let config = config::parse_config(source)?;
    let mut groups = HashMap::<String, Value>::new();
    let mut source_groups = std::collections::HashSet::new();
    for group in config::array(&config["proxy-groups"]) {
        let name = group["name"].as_str().unwrap();
        if edits.deleted_groups.iter().any(|g| g == name) {
            continue;
        }
        source_groups.insert(name.to_owned());
        let mut g = group.clone();
        if let Some(patch) = edits.group_overrides.get(name).and_then(Value::as_object) {
            g.as_object_mut().unwrap().extend(patch.clone());
        }
        groups.insert(name.into(), g);
    }
    for group in &edits.new_groups {
        groups.insert(
            group["name"]
                .as_str()
                .ok_or_else(|| Error::invalid("代理组名称无效"))?
                .into(),
            group.clone(),
        );
    }
    let nodes = config::array(&config["proxies"])
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .filter(|n| !edits.excluded_proxies.iter().any(|s| s == n))
        .collect::<std::collections::HashSet<_>>();
    if !nodes.contains(outlet) && !groups.contains_key(outlet) {
        return Err(Error::new(
            400,
            "请选择当前存在且未排除的代理节点或代理组作为 AI 出口",
        ));
    }
    let name = config::catalogue()["group_name"]
        .as_str()
        .unwrap()
        .to_owned();
    let previous = edits
        .ai_routing
        .as_ref()
        .map(|ai| ai.group.clone())
        .filter(|g| groups.contains_key(g));
    let target = previous.or_else(|| {
        groups
            .iter()
            .find(|(_, g)| g["name"] == name)
            .map(|(k, _)| k.clone())
    });
    let patch = json!({"type":"select","proxies":[outlet],"use":[],"include-all":false,"include-all-proxies":false,"include-all-providers":false,"filter":"","exclude-filter":""});
    let target = if let Some(target) = target {
        if target == outlet {
            return Err(Error::new(400, "AI 代理组不能选择自己作为出口"));
        }
        if source_groups.contains(&target) {
            let entry = edits
                .group_overrides
                .entry(target.clone())
                .or_insert(json!({}));
            entry
                .as_object_mut()
                .ok_or_else(|| Error::invalid("代理组修改无效"))?
                .extend(patch.as_object().unwrap().clone());
        } else {
            edits
                .new_groups
                .iter_mut()
                .find(|g| g["name"] == target)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
        }
        target
    } else {
        if nodes.contains(name.as_str()) {
            return Err(Error::new(
                400,
                "已有节点占用 AI 代理组名称，请先重命名该节点",
            ));
        }
        let mut group = patch;
        group["name"] = json!(name);
        edits.new_groups.push(group);
        name
    };
    edits.ai_routing = Some(config::AiRouting {
        group: target,
        enabled: true,
    });
    let preview = config::compile_config(source, &edits)?;
    if !config::array(&preview["errors"]).is_empty() {
        return Err(Error::fields(
            422,
            json!({"message":"AI 分流草稿未通过校验","errors":preview["errors"]}),
        ));
    }
    Ok(json!({"edits":edits,"preview":preview,"catalogue_version":config::catalogue()["version"]}))
}

fn header<'a>(request: &'a tiny_http::Request, name: &'static str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str())
}
fn respond(request: tiny_http::Request, reply: Reply, id: &str) {
    let mut response = tiny_http::Response::from_data(reply.bytes).with_status_code(reply.status);
    for (key, value) in [
        ("Content-Type", reply.kind.as_str()),
        ("Cache-Control", "no-store"),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
        ("X-Frame-Options", "DENY"),
        ("X-Operation-Id", id),
    ]
    .into_iter()
    .chain(reply.headers.iter().map(|(k, v)| (k.as_str(), v.as_str())))
    {
        if let Ok(header) = tiny_http::Header::from_bytes(key, value) {
            response.add_header(header);
        }
    }
    let _ = request.respond(response);
}
pub fn run_server(root: &Path, data: &Path, port: u16, parent: u32, token: &str) -> Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|_| Error::new(409, "本机管理端口已被占用"))?;
    let actual = listener.local_addr()?.port();
    let server = tiny_http::Server::from_listener(listener, None)
        .map_err(|_| Error::new(503, "本机服务无法启动"))?;
    let service = Service::new(root, data, parent, actual)?;
    let (queue, receiver) = mpsc::sync_channel::<(tiny_http::Request, u64, u64)>(48);
    let receiver = Arc::new(Mutex::new(receiver));
    for _ in 0..12 {
        let service = service.clone();
        let receiver = receiver.clone();
        let token = token.to_owned();
        std::thread::spawn(move || loop {
            let (request, ticket, epoch) = match receiver.lock().unwrap().recv() {
                Ok(r) => r,
                Err(_) => break,
            };
            let id = util::key();
            let started = Instant::now();
            let path = request.url().to_owned();
            let method = request.method().as_str().to_owned();
            let mut request = request;
            let outcome =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Reply> {
                    let host = header(&request, "Host").unwrap_or("");
                    if ![
                        format!("127.0.0.1:{actual}"),
                        format!("localhost:{actual}"),
                        "127.0.0.1".into(),
                        "localhost".into(),
                    ]
                    .contains(&host.to_owned())
                    {
                        return Err(Error::new(400, "无效的本机服务地址"));
                    }
                    let guard_path = util::decode(path.split('?').next().unwrap_or(""))?;
                    if guard_path.contains(['\\', '\0'])
                        || guard_path.split('/').any(|s| s == ".." || s == ".")
                    {
                        return Err(Error::new(400, "接口路径无效"));
                    }
                    if guard_path.starts_with("/api/") && !token.is_empty() {
                        let supplied = header(&request, "X-Clash-Desktop-Token").unwrap_or("");
                        if supplied.len() != token.len()
                            || supplied
                                .bytes()
                                .zip(token.bytes())
                                .fold(0u8, |x, (a, b)| x | (a ^ b))
                                != 0
                        {
                            return Err(Error::new(403, "此配置服务由 Tauri 桌面程序独占管理"));
                        }
                    }
                    if !["GET", "HEAD", "OPTIONS"].contains(&method.as_str()) {
                        if header(&request, "X-Clash-Studio") != Some("1") {
                            return Err(Error::new(403, "缺少本地工作台请求标识"));
                        }
                        if let Some(origin) = header(&request, "Origin") {
                            if ![
                                format!("http://127.0.0.1:{actual}"),
                                format!("http://localhost:{actual}"),
                                "http://127.0.0.1:5173".into(),
                                "http://localhost:5173".into(),
                            ]
                            .contains(&origin.to_owned())
                            {
                                return Err(Error::new(403, "不允许跨站修改本地配置"));
                            }
                        }
                    }
                    if method == "POST"
                        && [
                            "/api/client/runtime/stop",
                            "/api/client/probe/stop",
                            "/api/client/prepare-exit",
                            "/api/shutdown",
                        ]
                        .contains(&path.split('?').next().unwrap_or(""))
                    {
                        service.probe.cancel();
                        if path.contains("runtime/stop")
                            || path.contains("prepare-exit")
                            || path.contains("shutdown")
                        {
                            service.cancel_applies();
                        }
                    }
                    let mut bytes = Vec::new();
                    request
                        .as_reader()
                        .take((config::MAX_BYTES * 3 + 1) as u64)
                        .read_to_end(&mut bytes)?;
                    if bytes.len() > config::MAX_BYTES * 3 {
                        return Err(Error::new(413, "请求过大"));
                    }
                    let body = if bytes.is_empty() {
                        json!({})
                    } else {
                        serde_json::from_slice(&bytes)?
                    };
                    service.route(&method, &path, body, &id, ticket, epoch)
                }));
            let reply = match outcome {
                Ok(Ok(reply)) => reply,
                Ok(Err(error)) => {
                    if error.status >= 500 {
                        service.failure(&id, "request", &error);
                    }
                    Reply::json(error.status, error.wire(&id))
                }
                Err(_) => {
                    let error = Error::new(500, "操作未完成，请查看运行诊断后重试");
                    service.failure(&id, "request-panic", &error);
                    Reply::json(500, error.wire(&id))
                }
            };
            let category = if path == "/api/client/runtime" {
                "status"
            } else if path.contains("/runtime/") && method != "GET" {
                "control"
            } else {
                "other"
            };
            {
                let mut metrics = service.metrics.lock().unwrap();
                let samples = metrics.entry(category.into()).or_default();
                if samples.len() >= 256 {
                    samples.pop_front();
                }
                samples.push_back(started.elapsed().as_secs_f64() * 1000.);
            }
            respond(request, reply, &id);
        });
    }
    println!("Clash Studio Rust backend: http://127.0.0.1:{actual}");
    while !service.closing.load(Ordering::SeqCst) && platform::parent_alive(parent) {
        if let Some(request) = server.recv_timeout(Duration::from_millis(200))? {
            if let Err(
                mpsc::TrySendError::Full((request, _, _))
                | mpsc::TrySendError::Disconnected((request, _, _)),
            ) = queue.try_send((
                request,
                service.probe.epoch.load(Ordering::SeqCst),
                service.runtime.cancel.load(Ordering::SeqCst),
            )) {
                let error = Error::new(429, "本机服务繁忙，请稍后重试");
                respond(request, Reply::json(429, error.wire("busy")), "busy");
            }
        }
    }
    service.close();
    drop(queue);
    Ok(())
}

/// Internal same-executable entry; test CLI and Tauri call this before UI setup.
pub fn dispatch(args: &[String]) -> Option<Result<()>> {
    if args.first().map(String::as_str) == Some("--core-watchdog") {
        return Some(platform::watchdog(&args[1..]));
    }
    if args.first().map(String::as_str) != Some("--native-backend") {
        return None;
    }
    Some((|| {
        let arg = |name: &str| {
            args.iter()
                .position(|v| v == name)
                .and_then(|i| args.get(i + 1))
                .ok_or_else(|| Error::invalid(format!("缺少内部参数 {name}")))
        };
        let root = PathBuf::from(arg("--root")?);
        let data = PathBuf::from(arg("--data-dir")?);
        let port = arg("--port")?
            .parse()
            .map_err(|_| Error::invalid("管理端口无效"))?;
        let parent = arg("--parent")?
            .parse()
            .map_err(|_| Error::invalid("父进程无效"))?;
        let token = std::env::var("CLASH_STUDIO_DESKTOP_TOKEN").unwrap_or_default();
        run_server(&root, &data, port, parent, &token)
    })())
}
