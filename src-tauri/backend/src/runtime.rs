use crate::{
    config,
    error::{Error, Result},
    platform,
    settings::{self, Settings},
    util,
};
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream, UdpSocket},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

enum Process {
    Local { child: Child, _job: platform::Job },
    Elevated(u32),
}
impl Process {
    fn pid(&self) -> u32 {
        match self {
            Self::Local { child, .. } => child.id(),
            Self::Elevated(pid) => *pid,
        }
    }
    fn alive(&mut self) -> bool {
        match self {
            Self::Local { child, .. } => child.try_wait().ok().flatten().is_none(),
            Self::Elevated(pid) => platform::parent_alive(*pid),
        }
    }
}
struct State {
    process: Option<Process>,
    controller: u16,
    secret: String,
    active: Value,
    composed: Value,
    row: Value,
    events: VecDeque<Value>,
    operation: Value,
    mode: String,
    egress: u64,
    core_version: String,
    traffic: Value,
    raw: [u64; 2],
    offset: [u64; 2],
    connections: Option<(Instant, u32, Value)>,
    choices_signature: Option<Value>,
}
pub struct Runtime {
    pub root: PathBuf,
    pub data: PathBuf,
    pub directory: PathBuf,
    pub binary: PathBuf,
    pub executable: PathBuf,
    pub preferences: Mutex<Settings>,
    pub lifecycle: Mutex<()>,
    state: Mutex<State>,
    pub elevation: Mutex<platform::Elevation>,
    pub proxy: platform::Proxy,
    pub cancel: AtomicU64,
    client: Client,
    proxy_cache: Mutex<(Instant, Value)>,
}
#[derive(Clone)]
struct Snapshot {
    active: Value,
    composed: Value,
    row: Value,
    payload: String,
    owned: bool,
    choices: Value,
}
impl Runtime {
    pub fn new(root: &Path, data: &Path) -> Result<Arc<Self>> {
        Self::with_launcher(root, data, &std::env::current_exe()?)
    }
    pub fn with_launcher(root: &Path, data: &Path, executable: &Path) -> Result<Arc<Self>> {
        let normal_root = util::external_path(root);
        let normal_data = util::external_path(data);
        let root = normal_root.as_path();
        let data = normal_data.as_path();
        fs::create_dir_all(data.join("runtime"))?;
        let settings = Settings::load(&data.join("client-settings.json"))?;
        let mode = util::read_json(&data.join("routing-mode.json"))
            .ok()
            .and_then(|v| v["mode"].as_str().map(str::to_owned))
            .filter(|s| ["rule", "global", "direct"].contains(&s.as_str()))
            .unwrap_or("rule".into());
        let runtime = Arc::new(Self {
            root: root.into(),
            data: data.into(),
            directory: data.join("runtime"),
            binary: platform::binary(root),
            executable: executable.into(),
            preferences: Mutex::new(settings),
            lifecycle: Mutex::new(()),
            state: Mutex::new(State {
                process: None,
                controller: 0,
                secret: format!("{}{}", util::key(), util::key()),
                active: Value::Null,
                composed: Value::Null,
                row: Value::Null,
                events: VecDeque::new(),
                operation: Value::Null,
                mode,
                egress: 0,
                core_version: String::new(),
                traffic: json!({"running":false,"session":"","upload":0,"download":0,"connections":0}),
                raw: [0; 2],
                offset: [0; 2],
                connections: None,
                choices_signature: None,
            }),
            elevation: Mutex::new(platform::Elevation::new(root, data)),
            proxy: platform::Proxy::new(data),
            cancel: AtomicU64::new(0),
            client: Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(8))
                .build()
                .map_err(|_| Error::new(503, "本机控制客户端初始化失败"))?,
            proxy_cache: Mutex::new((
                Instant::now(),
                json!({"supported":cfg!(any(windows,target_os="linux")),"enabled":false,"owned":false,"server":"","confirmed":false}),
            )),
        });
        if crate::geodata::seed(root, &runtime.directory).is_err() {
            runtime.event("内置规则数据库初始化未完成，请检查资源完整性");
        }
        if runtime.proxy.has_backup() {
            match runtime.proxy.restore() {
                Ok(v) if v["restored"] == true => runtime.event("检测到上次代理备份，已恢复"),
                _ => runtime.event("上次代理备份未恢复，请检查系统代理状态"),
            }
        }
        let weak = Arc::downgrade(&runtime);
        std::thread::spawn(move || {
            if let Some(runtime) = weak.upgrade() {
                let version = if runtime.binary.exists() {
                    util::output(
                        util::command(&runtime.binary).arg("-v"),
                        Duration::from_secs(3),
                    )
                    .ok()
                    .filter(|o| o.status.success())
                    .map(|o| {
                        String::from_utf8_lossy(&o.stdout)
                            .lines()
                            .next()
                            .unwrap_or("")
                            .chars()
                            .take(180)
                            .collect()
                    })
                    .unwrap_or("读取失败".into())
                } else {
                    "未安装".into()
                };
                runtime.state.lock().unwrap().core_version = version;
            }
        });
        let weak = Arc::downgrade(&runtime);
        std::thread::spawn(move || loop {
            let Some(runtime) = weak.upgrade() else {
                break;
            };
            runtime.refresh_proxy();
            drop(runtime);
            std::thread::sleep(Duration::from_secs(5));
        });
        Ok(runtime)
    }
    pub fn event(&self, message: &str) {
        let mut state = self.state.lock().unwrap();
        if state.events.len() >= 80 {
            state.events.pop_front();
        }
        state.events.push_back(
            json!({"time":chrono::Local::now().format("%H:%M:%S").to_string(),"message":message}),
        );
    }
    pub fn alive(&self) -> bool {
        self.state
            .lock()
            .unwrap()
            .process
            .as_mut()
            .is_some_and(Process::alive)
    }
    pub fn pid(&self) -> u32 {
        self.state
            .lock()
            .unwrap()
            .process
            .as_ref()
            .map(Process::pid)
            .unwrap_or(0)
    }
    pub fn active(&self) -> Value {
        let mut state = self.state.lock().unwrap();
        if state.process.as_mut().is_some_and(Process::alive) {
            state.active.clone()
        } else {
            Value::Null
        }
    }
    pub fn settings(&self) -> Settings {
        self.preferences.lock().unwrap().clone()
    }
    pub fn invalidate(&self) {
        let mut state = self.state.lock().unwrap();
        state.egress += 1;
        state.connections = None;
    }
    pub fn identity(&self) -> Value {
        let mut state = self.state.lock().unwrap();
        let pid = state
            .process
            .as_mut()
            .and_then(|p| if p.alive() { Some(p.pid()) } else { None })
            .unwrap_or(0);
        json!([pid, state.active["hash"], state.mode, state.egress])
    }
    pub fn observe_identity(&self) -> Result<Value> {
        if self.alive() {
            self.request("GET", "/proxies", None, Duration::from_secs(8))?;
        }
        Ok(self.identity())
    }
    pub fn mode(&self) -> String {
        self.state.lock().unwrap().mode.clone()
    }
    pub fn status(&self) -> Value {
        let proxy = {
            let cache = self.proxy_cache.lock().unwrap();
            let mut value = cache.1.clone();
            value["stale"] = json!(cache.0.elapsed() > Duration::from_secs(5));
            value
        };
        let helper = self.elevation.try_lock().is_ok_and(|e| e.ready());
        let mut state = self.state.lock().unwrap();
        let running = state.process.as_mut().is_some_and(Process::alive);
        let active = if running {
            state.active.clone()
        } else {
            Value::Null
        };
        let pid = if running {
            state.process.as_ref().unwrap().pid().to_string()
        } else {
            String::new()
        };
        json!({"running":running,"installed":self.binary.is_file(),"routing_mode":state.mode,"active":active,"core_version":if state.core_version.is_empty(){"读取中…"}else{&state.core_version},"proxy":proxy,"events":state.events,"operation":state.operation,"sampled_at":util::now(),"session":pid,"egress_version":state.egress,"tun":{"supported":cfg!(any(windows,target_os="linux")),"admin":platform::is_admin()||helper,"helper":cfg!(windows)&&helper,"enabled":active["tun"]==true,"stack":active["tun_stack"].as_str().unwrap_or("mixed"),"device":"ClashStudio","driver_installed":self.binary.parent().unwrap().join("wintun.dll").is_file(),"conflicts":[]}})
    }
    pub fn refresh_proxy(&self) {
        match self.proxy.status() {
            Ok(mut value) => {
                value["confirmed"] = json!(true);
                value["sampled_at"] = json!(util::now());
                *self.proxy_cache.lock().unwrap() = (Instant::now(), value);
            }
            Err(_) => self.proxy_cache.lock().unwrap().1["confirmed"] = json!(false),
        }
    }
    pub fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value> {
        let (pid, controller, secret) = {
            let mut state = self.state.lock().unwrap();
            if !state.process.as_mut().is_some_and(Process::alive) {
                return Err(Error::new(409, "内核未运行，请先应用配置并启动"));
            }
            (
                state.process.as_ref().unwrap().pid(),
                state.controller,
                state.secret.clone(),
            )
        };
        let mut request = self
            .client
            .request(
                reqwest::Method::from_bytes(method.as_bytes())
                    .map_err(|_| Error::invalid("请求方法无效"))?,
                format!("http://127.0.0.1:{controller}{path}"),
            )
            .bearer_auth(secret)
            .timeout(timeout);
        if let Some(body) = body {
            request = request.json(body);
        }
        let mut response = request
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .map_err(|_| Error::new(502, "内核请求失败，操作未确认成功；请检查配置和内核状态"))?;
        let mut bytes = Vec::new();
        response
            .by_ref()
            .take(32 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::new(502, "内核响应读取失败"))?;
        if bytes.len() > 32 * 1024 * 1024 {
            return Err(Error::new(502, "内核响应超过限制"));
        }
        let value = if bytes.is_empty() {
            json!({})
        } else {
            serde_json::from_slice(&bytes).map_err(|_| Error::new(502, "内核响应格式无效"))?
        };
        if self.pid() != pid || !self.alive() {
            return Err(Error::new(409, "内核会话已改变，请重试"));
        }
        if method == "GET" && path == "/proxies" {
            let signature = value["proxies"]
                .as_object()
                .map(|p| {
                    p.iter()
                        .filter(|(_, v)| v.get("all").is_some())
                        .map(|(k, v)| (k.clone(), v["now"].clone()))
                        .collect::<serde_json::Map<_, _>>()
                })
                .unwrap_or_default();
            let signature = Value::Object(signature);
            let mut state = self.state.lock().unwrap();
            if state
                .choices_signature
                .as_ref()
                .is_some_and(|old| old != &signature)
            {
                state.egress += 1;
            }
            state.choices_signature = Some(signature);
        }
        Ok(value)
    }
    pub fn prepared(&self, composed: &Value, port: u16, tun: bool, stack: &str) -> Result<String> {
        let state = self.state.lock().unwrap();
        settings::prepare(
            &composed["config"],
            &self.settings(),
            port,
            state.controller,
            &state.secret,
            &state.mode,
            tun,
            stack,
            cfg!(target_os = "linux"),
        )
    }
    pub fn cancel(&self) {
        self.cancel.fetch_add(1, Ordering::SeqCst);
    }
    fn check(&self, epoch: u64) -> Result<()> {
        if self.cancel.load(Ordering::SeqCst) != epoch {
            return Err(Error::fields(
                409,
                json!({"code":"OPERATION_CANCELLED","message":"操作已取消，未提交新配置"}),
            ));
        }
        Ok(())
    }
    fn phase(&self, phase: &str, id: &str) {
        let mut state = self.state.lock().unwrap();
        if state.operation["operation_id"] != id {
            state.operation = json!({"operation_id":id,"started_at":util::now()});
        }
        state.operation["phase"] = json!(phase);
        state.operation["updated_at"] = json!(util::now());
    }
    fn snapshot(&self) -> Result<Option<Snapshot>> {
        if !self.alive() {
            return Ok(None);
        }
        let proxies = self.request("GET", "/proxies", None, Duration::from_secs(8))?;
        let choices = proxies["proxies"]
            .as_object()
            .map(|p| {
                p.iter()
                    .filter(|(_, v)| v["type"] == "Selector" && v["now"].is_string())
                    .map(|(k, v)| (k.clone(), v["now"].clone()))
                    .collect::<serde_json::Map<_, _>>()
            })
            .unwrap_or_default();
        let state = self.state.lock().unwrap();
        Ok(Some(Snapshot {
            active: state.active.clone(),
            composed: state.composed.clone(),
            row: state.row.clone(),
            payload: fs::read_to_string(self.directory.join("active.yaml"))?,
            owned: self.proxy.status()?["owned"] == true,
            choices: Value::Object(choices),
        }))
    }
    #[allow(clippy::too_many_arguments)]
    pub fn apply(
        &self,
        composed: Value,
        row: Value,
        port: u16,
        tun: bool,
        stack: &str,
        capture: Option<&str>,
        epoch: u64,
        id: &str,
        validator: impl Fn() -> Result<()>,
    ) -> Result<Value> {
        let _guard = self.lifecycle.lock().unwrap();
        self.check(epoch)?;
        self.phase("preparing", id);
        if port < 1024 || !["mixed", "system", "gvisor"].contains(&stack) {
            return Err(Error::invalid("代理端口或 TUN 协议栈无效"));
        }
        if composed["errors"].as_array().is_some_and(|v| !v.is_empty()) {
            return Err(Error::fields(
                422,
                json!({"message":"模块配置未通过校验","errors":composed["errors"]}),
            ));
        }
        if row["enabled"] != true && row["enabled"] != 1 {
            return Err(Error::invalid("订阅已停用"));
        }
        if !self.binary.is_file() {
            return Err(Error::new(503, "缺少随附的 Mihomo 内核"));
        }
        if tun {
            let conflicts = platform::other_cores(self.pid());
            if !conflicts.is_empty() {
                return Err(Error::new(
                    409,
                    format!("检测到其他代理内核，请先关闭：{}", conflicts.join("、")),
                ));
            }
            if cfg!(windows) && !self.binary.parent().unwrap().join("wintun.dll").is_file() {
                return Err(Error::new(503, "缺少 bin/wintun.dll"));
            }
        }
        let old = self.snapshot()?;
        if old.as_ref().is_some_and(|s| s.active["mixed_port"] != port) {
            return Err(Error::new(409, "修改代理端口需要先停止内核"));
        }
        if old.is_none() {
            let tcp = util::bind_tcp_preflight(port)
                .map_err(|_| Error::new(409, format!("代理端口 {port} 已被占用")))?;
            let _udp = UdpSocket::bind(("127.0.0.1", port))
                .map_err(|_| Error::new(409, "代理 UDP 端口已被占用"))?;
            drop(tcp);
            self.state.lock().unwrap().controller =
                TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        }
        let payload = self.prepared(&composed, port, tun, stack)?;
        let candidate = self
            .directory
            .join(format!("candidate-{}.yaml", util::key()));
        util::atomic(&candidate, &payload)?;
        let mut loaded = false;
        let result = (|| {
            crate::geodata::seed(&self.root, &self.directory)?;
            self.phase("validating", id);
            self.validate(&candidate, epoch)?;
            self.check(epoch)?;
            validator()?;
            if tun && !platform::is_admin() {
                self.elevation.lock().unwrap().ensure()?;
            }
            let migrating = tun
                && old.as_ref().is_some_and(|s| s.active["tun"] != true)
                && (cfg!(target_os = "linux") || !platform::is_admin());
            self.phase("loading", id);
            self.check(epoch)?;
            if migrating {
                loaded = true;
                self.stop_locked(false);
            }
            loaded = true;
            if self.alive() {
                self.request(
                    "PUT",
                    "/configs?force=true",
                    Some(&json!({"path":util::external_path(&candidate)})),
                    Duration::from_secs(40),
                )?;
            } else {
                self.start(&candidate, tun, port, epoch)?;
            }
            self.verify_tun(tun)?;
            self.check(epoch)?;
            self.phase("restoring-selectors", id);
            self.restore_selectors(&self.selections(row["id"].as_str().unwrap_or(""))?, epoch)?;
            validator()?;
            self.check(epoch)?;
            if let Some(mode) = capture {
                self.phase("capture", id);
                if mode == "system" {
                    self.proxy.enable(port)?;
                } else {
                    let restored = self.proxy.restore()?;
                    if self.proxy.has_backup() && restored["restored"] != true {
                        return Err(Error::new(409, "系统代理恢复未确认"));
                    }
                }
            }
            self.phase("persisting", id);
            util::atomic(&self.directory.join("active.yaml"), &payload)?;
            self.check(epoch)?;
            {
                let mut state = self.state.lock().unwrap();
                state.active = json!({"profile_id":row["id"],"title":row["title"],"revision":row["revision"],"workspace_revision":composed["workspace_revision"],"mixed_port":port,"hash":&util::hash(payload.as_bytes())[..12],"tun":tun,"tun_stack":stack});
                state.composed = composed.clone();
                state.row = row.clone();
                state.egress += 1;
                state.connections = None;
            }
            self.event(&format!(
                "已应用「{}」v{} · 模块版本 {}",
                row["title"].as_str().unwrap_or(""),
                row["revision"],
                composed["workspace_revision"]
            ));
            Ok(())
        })();
        let _ = fs::remove_file(&candidate);
        match result {
            Ok(()) => {
                self.phase("succeeded", id);
                self.refresh_proxy();
                Ok(self.status())
            }
            Err(error) => {
                let mut restored = false;
                if loaded {
                    self.phase("rolling-back", id);
                    if self.cancel.load(Ordering::SeqCst) == epoch {
                        if let Some(old) = &old {
                            restored = self.rollback(old, epoch).is_ok();
                        }
                    }
                    if !restored {
                        self.stop_locked(false);
                    }
                }
                self.phase(
                    if self.cancel.load(Ordering::SeqCst) != epoch {
                        "cancelled"
                    } else {
                        "failed"
                    },
                    id,
                );
                Err(Error::fields(
                    error.status,
                    json!({"message":error.message(),"code":error.detail["code"].as_str().unwrap_or(if error.status==409{"CONFLICT"}else{"CORE_UNCONFIRMED"}),"rollback":{"attempted":loaded,"restored":restored,"stopped":loaded&&!restored}}),
                ))
            }
        }
    }
    fn validate(&self, candidate: &Path, epoch: u64) -> Result<()> {
        let log = fs::File::create(self.directory.join("validation.log"))?;
        let mut child = util::command(&self.binary)
            .arg("-t")
            .arg("-d")
            .arg(util::external_path(&self.directory))
            .arg("-f")
            .arg(util::external_path(candidate))
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log))
            .spawn()?;
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            if let Some(status) = child.try_wait()? {
                if status.success() {
                    return Ok(());
                }
                return Err(Error::invalid(
                    "Mihomo 配置校验未通过；旧配置已保留。详情见 data/runtime/validation.log",
                ));
            }
            if let Err(error) = self.check(epoch) {
                platform::terminate(&mut child, Duration::from_secs(1));
                return Err(error);
            }
            if Instant::now() >= deadline {
                platform::terminate(&mut child, Duration::from_secs(1));
                return Err(Error::new(504, "内核配置校验超时；旧配置已保留"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn start(&self, candidate: &Path, tun: bool, port: u16, epoch: u64) -> Result<()> {
        let process = if tun && cfg!(windows) && !platform::is_admin() {
            Process::Elevated(self.elevation.lock().unwrap().launch(candidate)?)
        } else {
            let mut child =
                platform::spawn_core(&self.binary, &self.directory, candidate, &self.executable)?;
            let job = match platform::Job::attach(&child) {
                Ok(job) => job,
                Err(e) => {
                    platform::terminate(&mut child, Duration::from_secs(1));
                    return Err(e);
                }
            };
            let writer = Arc::new(Mutex::new(()));
            if let Some(stream) = child.stdout.take() {
                drain(stream, self.directory.join("core.log"), writer.clone());
            }
            if let Some(stream) = child.stderr.take() {
                drain(stream, self.directory.join("core.log"), writer);
            }
            Process::Local { child, _job: job }
        };
        {
            let mut state = self.state.lock().unwrap();
            state.process = Some(process);
            state.raw = [0; 2];
            state.offset = [0; 2];
            state.connections = None;
            state.traffic = json!({"running":true,"session":state.process.as_ref().unwrap().pid().to_string(),"upload":0,"download":0,"connections":0});
        }
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            self.check(epoch)?;
            if !self.alive() {
                return Err(Error::new(
                    502,
                    "内核启动后退出，请检查 data/runtime/core.log",
                ));
            }
            if self
                .request("GET", "/version", None, Duration::from_millis(400))
                .is_ok()
                && TcpStream::connect_timeout(
                    &([127, 0, 0, 1], port).into(),
                    Duration::from_millis(200),
                )
                .is_ok()
            {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(Error::new(
                    502,
                    "内核启动超时，请检查 data/runtime/core.log",
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn verify_tun(&self, enabled: bool) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let configs = self.request("GET", "/configs", None, Duration::from_secs(2))?;
            let present = if cfg!(target_os = "linux") && enabled {
                Path::new("/sys/class/net/ClashStudio").exists()
            } else {
                true
            };
            if (configs["tun"]["enable"] == true) == enabled && present {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(Error::new(502, "内核返回的 TUN 状态或网卡与请求不一致"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    fn rollback(&self, old: &Snapshot, epoch: u64) -> Result<()> {
        let candidate = self
            .directory
            .join(format!("candidate-rollback-{}.yaml", util::key()));
        util::atomic(&candidate, &old.payload)?;
        let result = (|| {
            if self.alive() {
                self.request(
                    "PUT",
                    "/configs?force=true",
                    Some(&json!({"path":util::external_path(&candidate)})),
                    Duration::from_secs(40),
                )?;
            } else {
                self.start(
                    &candidate,
                    old.active["tun"] == true,
                    old.active["mixed_port"].as_u64().unwrap_or(17890) as u16,
                    epoch,
                )?;
            }
            self.verify_tun(old.active["tun"] == true)?;
            self.restore_selectors(&old.choices, epoch)?;
            if old.owned {
                self.proxy
                    .enable(old.active["mixed_port"].as_u64().unwrap_or(17890) as u16)?;
            } else {
                self.proxy.restore()?;
            }
            util::atomic(&self.directory.join("active.yaml"), &old.payload)?;
            let mut state = self.state.lock().unwrap();
            state.active = old.active.clone();
            state.row = old.row.clone();
            state.composed = old.composed.clone();
            state.connections = None;
            state.egress += 1;
            Ok(())
        })();
        let _ = fs::remove_file(candidate);
        result
    }
    fn restore_selectors(&self, choices: &Value, epoch: u64) -> Result<()> {
        let proxies = self.request("GET", "/proxies", None, Duration::from_secs(8))?;
        if let Some(choices) = choices.as_object() {
            for (name, selected) in choices {
                let group = &proxies["proxies"][name];
                if group["type"] == "Selector" && config::array(&group["all"]).contains(selected) {
                    self.check(epoch)?;
                    self.request(
                        "PUT",
                        &format!("/proxies/{}", util::segment(name)),
                        Some(&json!({"name":selected})),
                        Duration::from_secs(8),
                    )?;
                    let actual = self.request("GET", "/proxies", None, Duration::from_secs(8))?;
                    if actual["proxies"][name]["now"] != *selected {
                        return Err(Error::new(502, "节点恢复未确认"));
                    }
                }
            }
        }
        Ok(())
    }
    pub fn selections(&self, profile: &str) -> Result<Value> {
        let selections = if self.data.join("proxy-selections.json").is_file() {
            util::read_json(&self.data.join("proxy-selections.json"))?
        } else {
            json!({})
        };
        Ok(selections[profile].clone())
    }
    pub fn save_selection(&self, profile: &str, group: &str, name: &str) -> Result<()> {
        let path = self.data.join("proxy-selections.json");
        let mut selections = if path.is_file() {
            util::read_json(&path)?
        } else {
            json!({})
        };
        if !selections[profile].is_object() {
            selections[profile] = json!({});
        }
        selections[profile][group] = json!(name);
        util::write_json(&path, &selections)
    }
    pub fn stop(&self, id: &str) -> Value {
        self.cancel();
        let _guard = self.lifecycle.lock().unwrap();
        self.phase("stopping", id);
        self.stop_locked(true);
        self.phase("succeeded", id);
        self.refresh_proxy();
        self.status()
    }
    fn stop_locked(&self, sample: bool) {
        if self.alive() {
            if sample {
                let _ = self.traffic();
            }
            let _ = self.request(
                "PATCH",
                "/configs",
                Some(&json!({"tun":{"enable":false}})),
                Duration::from_secs(1),
            );
        }
        if self.proxy.restore().is_err() {
            self.event("系统代理恢复失败，请检查系统代理状态");
        }
        let process = self.state.lock().unwrap().process.take();
        if let Some(mut process) = process {
            match &mut process {
                Process::Local { child, .. } => platform::terminate(child, Duration::from_secs(6)),
                Process::Elevated(pid) => {
                    let _ = self.elevation.lock().unwrap().stop(*pid);
                }
            }
        }
        let mut state = self.state.lock().unwrap();
        state.active = Value::Null;
        state.row = Value::Null;
        state.composed = Value::Null;
        state.connections = None;
        state.choices_signature = None;
        state.egress += 1;
        state.traffic["running"] = json!(false);
        state.traffic["connections"] = json!(0);
    }
    pub fn cleanup(&self) {
        self.stop("shutdown");
        self.elevation.lock().unwrap().close();
    }
    pub fn monitor(&self) {
        let exited = {
            let mut state = self.state.lock().unwrap();
            state.process.as_mut().is_some_and(|p| !p.alive())
        };
        if exited {
            if let Ok(_guard) = self.lifecycle.try_lock() {
                self.stop_locked(false);
                self.event("内核已退出；已尝试恢复系统代理");
            }
        }
    }
    pub fn connections(&self) -> Result<Value> {
        if !self.alive() {
            return Ok(
                json!({"connections":[],"uploadTotal":0,"downloadTotal":0,"session":"","sampled_at":util::now(),"stale":false}),
            );
        }
        let pid = self.pid();
        {
            let state = self.state.lock().unwrap();
            if let Some((at, session, value)) = &state.connections {
                if *session == pid && at.elapsed() < Duration::from_millis(900) {
                    return Ok(value.clone());
                }
            }
        }
        let mut value = self.request("GET", "/connections", None, Duration::from_secs(2))?;
        value["session"] = json!(pid.to_string());
        value["sampled_at"] = json!(util::now());
        value["stale"] = json!(false);
        if self.pid() != pid {
            return Err(Error::conflict());
        }
        let mut state = self.state.lock().unwrap();
        if !state
            .process
            .as_mut()
            .is_some_and(|p| p.pid() == pid && p.alive())
        {
            return Err(Error::conflict());
        }
        state.connections = Some((Instant::now(), pid, value.clone()));
        Ok(value)
    }
    pub fn traffic(&self) -> Result<Value> {
        if self.alive() {
            let sample = self.connections()?;
            let mut state = self.state.lock().unwrap();
            for (i, key) in ["upload", "download"].iter().enumerate() {
                let raw = sample[format!("{key}Total")].as_u64().unwrap_or(0);
                if raw < state.raw[i] {
                    state.offset[i] += state.raw[i];
                }
                state.raw[i] = raw;
            }
            state.traffic = json!({"running":true,"session":sample["session"],"upload":state.raw[0]+state.offset[0],"download":state.raw[1]+state.offset[1],"connections":config::array(&sample["connections"]).len(),"sampled_at":sample["sampled_at"],"stale":false});
        }
        Ok(self.state.lock().unwrap().traffic.clone())
    }
    pub fn change_routing(&self, mode: &str) -> Result<Value> {
        if !["rule", "global", "direct"].contains(&mode) {
            return Err(Error::invalid("代理模式无效"));
        }
        let _guard = self.lifecycle.lock().unwrap();
        let old = self.mode();
        let running = self.alive();
        let path = self.directory.join("active.yaml");
        let previous = fs::read(&path).ok();
        if running {
            self.request(
                "PATCH",
                "/configs",
                Some(&json!({"mode":mode})),
                Duration::from_secs(8),
            )?;
            if self.request("GET", "/configs", None, Duration::from_secs(8))?["mode"] != mode {
                return Err(Error::new(502, "代理模式切换未确认"));
            }
        }
        let persist = (|| {
            if running {
                if let Some(bytes) = &previous {
                    let mut config = config::parse_config(
                        std::str::from_utf8(bytes)
                            .map_err(|_| Error::invalid("运行配置编码无效"))?,
                    )?;
                    config["mode"] = json!(mode);
                    util::atomic(&path, config::dump_config(&config)?)?;
                }
            }
            util::write_json(&self.data.join("routing-mode.json"), &json!({"mode":mode}))
        })();
        if let Err(error) = persist {
            if running {
                let _ = self.request(
                    "PATCH",
                    "/configs",
                    Some(&json!({"mode":old})),
                    Duration::from_secs(8),
                );
                if let Some(bytes) = previous {
                    let _ = util::atomic(&path, bytes);
                }
            }
            return Err(error);
        }
        self.state.lock().unwrap().mode = mode.into();
        self.invalidate();
        Ok(self.status())
    }
    pub fn current_inputs(&self) -> (Value, Value) {
        let state = self.state.lock().unwrap();
        (state.composed.clone(), state.row.clone())
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        self.cancel();
        self.stop_locked(false);
    }
}
fn drain(mut stream: impl Read + Send + 'static, path: PathBuf, lock: Arc<Mutex<()>>) {
    std::thread::spawn(move || {
        let mut bytes = [0u8; 65536];
        let mut writable = true;
        loop {
            let count = match stream.read(&mut bytes) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            if !writable {
                continue;
            }
            let _guard = lock.lock().unwrap();
            let result = (|| -> std::io::Result<()> {
                if fs::metadata(&path).is_ok_and(|m| m.len() + count as u64 > 4 * 1024 * 1024) {
                    let backup = path.with_extension("log.1");
                    let _ = fs::remove_file(&backup);
                    fs::rename(&path, backup)?;
                }
                let mut file = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)?;
                file.write_all(&bytes[..count])
            })();
            if result.is_err() {
                writable = false;
            }
        }
    });
}
