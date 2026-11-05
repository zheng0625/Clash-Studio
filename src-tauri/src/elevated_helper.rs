//! The desktop executable's windowless, session-scoped administrator mode.
//! Only the fixed bundled core can be launched; the backend owns the session.
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, LocalFree, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT},
    Security::{Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES},
    Storage::FileSystem::{ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
    System::{Pipes::{ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId,
        PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE},
        Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE}},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MAX_MESSAGE: usize = 65536;
const MAX_CONFIG: u64 = 16 * 1024 * 1024;
const LOG_BYTES: u64 = 4 * 1024 * 1024;
const FORBIDDEN: &[&str] = &["listeners", "external-controller-unix", "external-controller-pipe", "external-controller-tls",
    "external-ui", "external-ui-url", "external-ui-name", "port", "socks-port", "redir-port", "tproxy-port", "iptables"];

#[derive(Debug)]
struct LaunchError { code: &'static str, message: &'static str, os_error: Option<i32> }
impl std::fmt::Display for LaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(self.message) }
}
impl std::error::Error for LaunchError {}
fn launch_error(code: &'static str, message: &'static str, error: impl Into<Box<dyn std::error::Error>>) -> Box<dyn std::error::Error> {
    let error = error.into();
    Box::new(LaunchError { code, message, os_error:error.downcast_ref::<io::Error>().and_then(io::Error::raw_os_error) })
}
fn failure_reply(error: &(dyn std::error::Error + 'static)) -> Value {
    if let Some(error) = error.downcast_ref::<LaunchError>() {
        json!({"ok":false,"error":error.message,"code":error.code,"os_error":error.os_error})
    } else { json!({"ok":false,"error":"管理员助手未完成操作，请检查 data/runtime/core.log","code":"HELPER_OPERATION"}) }
}

struct Handle(HANDLE);
// Handles are used under a session lock or for read-only process waiting.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Handle {
    fn wait(&self, timeout: u32) -> u32 { unsafe { WaitForSingleObject(self.0, timeout) } }
}
impl Drop for Handle {
    fn drop(&mut self) { unsafe { CloseHandle(self.0); } }
}
fn wide(value: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain(Some(0)).collect()
}

struct Session {
    pipe: String,
    token: String,
    parent: u32,
    sid: String,
    directory: PathBuf,
}
impl Session {
    fn parse(args: &[String]) -> Result<Self> {
        if args.len() != 5 { return Err("Invalid helper arguments".into()); }
        let suffix = args[0].strip_prefix(r"\\.\pipe\ClashStudio-").ok_or("Invalid pipe")?;
        if suffix.len() != 40 || !suffix.bytes().all(|c| c.is_ascii_hexdigit())
            || args[1].len() != 64 || !args[1].bytes().all(|c| c.is_ascii_hexdigit())
            || !args[3].starts_with("S-1-") || !args[3].bytes().all(|c| c == b'S' || c == b'-' || c.is_ascii_digit())
            || !Path::new(&args[4]).is_absolute() { return Err("Invalid helper session".into()); }
        let parent = args[2].parse::<u32>()?;
        if parent == 0 { return Err("Invalid parent".into()); }
        Ok(Self { pipe: args[0].clone(), token: args[1].clone(), parent, sid: args[3].clone(),
            directory: Path::new(&args[4]).join("runtime").canonicalize()? })
    }
}

struct Pipe(Handle);
impl Pipe {
    fn create(name: &str, sid: &str) -> Result<Self> {
        let sddl = wide(format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{sid})"));
        let mut descriptor = std::ptr::null_mut();
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut descriptor, std::ptr::null_mut()) == 0 {
                return Err(io::Error::last_os_error().into());
            }
            let attributes = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor, bInheritHandle: 0 };
            let handle = CreateNamedPipeW(wide(name).as_ptr(), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_REJECT_REMOTE_CLIENTS,
                1, MAX_MESSAGE as u32, MAX_MESSAGE as u32, 0, &attributes);
            let error = io::Error::last_os_error();
            LocalFree(descriptor);
            if handle == INVALID_HANDLE_VALUE { return Err(error.into()); }
            Ok(Self(Handle(handle)))
        }
    }
    fn connect(&self, parent: u32) -> Result<()> {
        unsafe {
            if ConnectNamedPipe(self.0.0, std::ptr::null_mut()) == 0 && GetLastError() != ERROR_PIPE_CONNECTED {
                return Err(io::Error::last_os_error().into());
            }
            let mut peer = 0;
            if GetNamedPipeClientProcessId(self.0.0, &mut peer) == 0 || peer != parent {
                return Err("Unexpected pipe client".into());
            }
        }
        Ok(())
    }
    fn read(&self) -> Result<Value> {
        let mut buffer = vec![0u8; MAX_MESSAGE];
        let mut count = 0;
        unsafe {
            if ReadFile(self.0.0, buffer.as_mut_ptr(), buffer.len() as u32, &mut count, std::ptr::null_mut()) == 0 {
                return Err(io::Error::last_os_error().into());
            }
        }
        Ok(serde_json::from_slice(&buffer[..count as usize])?)
    }
    fn write(&self, value: &Value) -> Result<()> {
        let data = serde_json::to_vec(value)?;
        if data.len() > MAX_MESSAGE { return Err("Reply too large".into()); }
        let mut count = 0;
        unsafe {
            if WriteFile(self.0.0, data.as_ptr(), data.len() as u32, &mut count, std::ptr::null_mut()) == 0 {
                return Err(io::Error::last_os_error().into());
            }
        }
        if count as usize != data.len() { return Err("Incomplete pipe write".into()); }
        Ok(())
    }
}

fn authenticated(value: &Value, token: &str) -> bool {
    // Fixed-size comparison; never log the token, request or configuration.
    let supplied = value["token"].as_str().unwrap_or("").as_bytes();
    supplied.len() == token.len() && supplied.iter().zip(token.bytes()).fold(0u8, |diff, (a, b)| diff | (a ^ b)) == 0
}

fn candidate_path(directory: &Path, name: &str) -> Result<PathBuf> {
    if !name.starts_with("candidate-") || !name.ends_with(".yaml")
        || name.contains(['/', '\\', ':']) || Path::new(name).file_name().and_then(|s| s.to_str()) != Some(name) {
        return Err("Invalid candidate name".into());
    }
    let candidate = directory.join(name).canonicalize()?;
    if candidate.parent() != Some(directory) { return Err("Candidate outside runtime directory".into()); }
    Ok(candidate)
}

fn controller(config: &Value) -> Result<(String, String)> {
    let object = config.as_object().ok_or("Invalid configuration")?;
    for key in FORBIDDEN {
        if object.contains_key(*key) { return Err("Extra listener not allowed".into()); }
    }
    let address = config["external-controller"].as_str().ok_or("Missing controller")?;
    let port = address.strip_prefix("127.0.0.1:").ok_or("Controller must be loopback")?;
    if port.is_empty() || !port.bytes().all(|c| c.is_ascii_digit()) || port.parse::<u16>()? < 1024
        || !(1024..=65535).contains(&config["mixed-port"].as_u64().ok_or("Invalid mixed port")?) {
        return Err("Invalid port".into());
    }
    let secret = config["secret"].as_str().ok_or("Missing controller secret")?;
    if !(32..=128).contains(&secret.len()) || secret.chars().any(|c| c.is_control()) {
        return Err("Invalid controller secret".into());
    }
    Ok((address.into(), secret.into()))
}

fn parse_controller(text: &str) -> Result<(String, String)> {
    // Do not retain a second copy of every proxy/rule just to validate three
    // controller fields. The parser's default depth/alias budgets still apply.
    struct Fields(Value);
    impl<'de> serde::Deserialize<'de> for Fields {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
            struct Visitor;
            impl<'de> serde::de::Visitor<'de> for Visitor {
                type Value = Fields;
                fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result { formatter.write_str("a core configuration mapping") }
                fn visit_map<M: serde::de::MapAccess<'de>>(self, mut map: M) -> std::result::Result<Fields, M::Error> {
                    let mut values = serde_json::Map::new();
                    while let Some(key) = map.next_key::<String>()? {
                        if FORBIDDEN.contains(&key.as_str()) { return Err(serde::de::Error::custom("Extra listener not allowed")); }
                        if matches!(key.as_str(), "external-controller" | "secret" | "mixed-port") {
                            if values.contains_key(&key) { return Err(serde::de::Error::custom("Duplicate controller field")); }
                            values.insert(key, map.next_value::<Value>()?);
                        } else { map.next_value::<serde::de::IgnoredAny>()?; }
                    }
                    Ok(Fields(Value::Object(values)))
                }
            }
            deserializer.deserialize_map(Visitor)
        }
    }
    controller(&serde_saphyr::from_str::<Fields>(text)?.0)
}

struct RotatingLog { path: PathBuf, file: File, size: u64 }
impl RotatingLog {
    fn open(path: PathBuf) -> io::Result<Self> {
        // Match ProcessLog's bounded tail when an older installation has a huge log.
        if path.exists() && path.metadata()?.len() > LOG_BYTES {
            let mut old = File::open(&path)?;
            old.seek(SeekFrom::End(-(LOG_BYTES as i64)))?;
            let mut tail = Vec::with_capacity(LOG_BYTES as usize);
            old.read_to_end(&mut tail)?;
            drop(old);
            fs::write(&path, tail)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        Ok(Self { path, file, size })
    }
    fn write(&mut self, mut data: &[u8]) -> io::Result<()> {
        while !data.is_empty() {
            if self.size >= LOG_BYTES {
                // Release the Windows file handle before renaming log files.
                let placeholder = OpenOptions::new().write(true).open("NUL")?;
                drop(std::mem::replace(&mut self.file, placeholder));
                for index in (1..=2).rev() {
                    let source = if index == 1 { self.path.clone() } else { self.path.with_file_name("core.log.1") };
                    let target = self.path.with_file_name(format!("core.log.{index}"));
                    if source.exists() {
                        if target.exists() { fs::remove_file(&target)?; }
                        fs::rename(source, target)?;
                    }
                }
                self.file = File::create(&self.path)?;
                self.size = 0;
            }
            let count = data.len().min((LOG_BYTES - self.size) as usize);
            self.file.write_all(&data[..count])?;
            self.size += count as u64;
            data = &data[count..];
        }
        Ok(())
    }
}

struct ManagedCore {
    child: Child,
    _job: super::BackendJob,
    logger: Option<thread::JoinHandle<()>>,
    address: String,
    secret: String,
}
impl ManagedCore {
    fn stop(&mut self, disable_tun: bool) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            if disable_tun {
                if let Ok(client) = reqwest::blocking::Client::builder().no_proxy().timeout(Duration::from_secs(2)).build() {
                    let _ = client.patch(format!("http://{}/configs", self.address)).bearer_auth(&self.secret)
                        .json(&json!({"tun":{"enable":false}})).send();
                }
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(logger) = self.logger.take() {
            let until = Instant::now() + Duration::from_secs(1);
            while !logger.is_finished() && Instant::now() < until { thread::sleep(Duration::from_millis(10)); }
            if logger.is_finished() { let _ = logger.join(); }
        }
    }
}
impl Drop for ManagedCore {
    fn drop(&mut self) { self.stop(true); }
}

#[derive(Default)]
struct Core { process: Option<ManagedCore> }
impl Core {
    fn start(&mut self, directory: &Path, name: &str) -> Result<u32> {
        if let Some(process) = &mut self.process {
            if process.child.try_wait()?.is_none() { return Err("Core still running".into()); }
        }
        self.process.take();
        let candidate = candidate_path(directory, name).map_err(|e|launch_error("HELPER_CONFIG_PATH","管理员助手无法访问配置文件，请检查数据目录权限",e))?;
        let mut text = String::new();
        File::open(&candidate).and_then(|file|file.take(MAX_CONFIG + 1).read_to_string(&mut text))
            .map_err(|e|launch_error("HELPER_CONFIG_READ","管理员助手读取配置失败，请检查配置文件及目录权限",e))?;
        if text.len() as u64 > MAX_CONFIG { return Err("Configuration too large".into()); }
        let (address, secret) = parse_controller(&text).map_err(|e|launch_error("HELPER_CONFIG_VALIDATE","管理员助手未通过配置校验，请检查控制接口、端口及额外监听配置",e))?;
        let binary = super::project_root().join("bin").join(if cfg!(target_arch = "x86_64") {
            "mihomo-windows-amd64-compatible.exe"
        } else { "mihomo-windows-arm64.exe" });
        let log = RotatingLog::open(directory.join("core.log")).map_err(|e|launch_error("HELPER_LOG_OPEN","管理员助手无法打开内核日志，请检查文件占用或目录权限",e))?;
        let mut child = Command::new(binary).arg("-d").arg(clash_studio_backend::util::external_path(directory)).arg("-f").arg(clash_studio_backend::util::external_path(&candidate))
            .current_dir(super::project_root().join("bin"))
            .creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
            .map_err(|e|launch_error("HELPER_CORE_SPAWN","管理员助手无法启动随附内核，请检查内核文件及安全软件拦截记录",e))?;
        let job = match super::BackendJob::attach(&child) {
            Ok(job) => job,
            Err(error) => { let _ = child.kill(); let _ = child.wait(); return Err(launch_error("HELPER_CORE_JOB","管理员助手无法托管内核进程，请检查系统进程权限限制",error)); }
        };
        // Both pipes must be drained: controller/startup errors may use stderr.
        // Use a shared writer with bounded chunks instead of buffering whole lines.
        let writer = Arc::new(Mutex::new(Some(log)));
        let stdout = child.stdout.take().ok_or("Missing output pipe")?;
        let stderr = child.stderr.take().ok_or("Missing error pipe")?;
        let drain = |mut stream: Box<dyn Read + Send>, output: Arc<Mutex<Option<RotatingLog>>>| {
            thread::Builder::new().name("core-log".into()).spawn(move || {
                let mut buffer = [0u8; 65536];
                loop {
                    match stream.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(count) => if let Ok(mut writer) = output.lock() {
                            if writer.as_mut().is_some_and(|log| log.write(&buffer[..count]).is_err()) { *writer = None; }
                        },
                    }
                }
            })
        };
        let mut managed = ManagedCore { child, _job: job, logger: None, address, secret };
        managed.logger = Some(drain(Box::new(stdout), writer.clone())?);
        let error_log = drain(Box::new(stderr), writer)?;
        // Join both drains in one bounded-lifetime worker; stop waits at most 1s.
        let output_log = managed.logger.take().unwrap();
        managed.logger = Some(thread::Builder::new().name("core-log-join".into()).spawn(move || {
            let _ = output_log.join(); let _ = error_log.join();
        })?);
        let pid = managed.child.id();
        self.process = Some(managed);
        Ok(pid)
    }
    fn command(&mut self, value: &Value, directory: &Path) -> Result<Value> {
        match value["op"].as_str().ok_or("Missing operation")? {
            "ping" | "exit" => Ok(json!({"ok":true})),
            "start" => Ok(json!({"ok":true,"pid":self.start(directory, value["candidate"].as_str().ok_or("Missing candidate")?)?})),
            "poll" | "stop" => {
                let process = match self.process.as_mut() {
                    Some(process) if Some(process.child.id() as u64) == value["pid"].as_u64() => process,
                    _ => return Ok(json!({"ok":true,"code":-1})),
                };
                if value["op"] == "stop" { process.stop(false); }
                let code = process.child.try_wait()?.map(|s| s.code().unwrap_or(-1));
                Ok(json!({"ok":true,"code":code}))
            }
            _ => Err("Unsupported helper operation".into()),
        }
    }
    fn cleanup(&mut self) { if let Some(mut process) = self.process.take() { process.stop(true); } }
}

fn run(session: Session) -> Result<()> {
    let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, session.parent) };
    if raw.is_null() { return Err(io::Error::last_os_error().into()); }
    let parent = Handle(raw);
    let pipe = Pipe::create(&session.pipe, &session.sid)?;
    let state = Arc::new(Mutex::new(Core::default()));
    let connected = Arc::new(AtomicBool::new(false));
    let watcher_state = state.clone();
    let watcher_connected = connected.clone();
    thread::Builder::new().name("helper-parent".into()).spawn(move || {
        let until = Instant::now() + Duration::from_secs(35);
        loop {
            if parent.wait(250) != WAIT_TIMEOUT
                || (!watcher_connected.load(Ordering::SeqCst) && Instant::now() >= until) {
                if let Ok(mut core) = watcher_state.lock() { core.cleanup(); }
                std::process::exit(0);
            }
        }
    })?;
    let result = (|| -> Result<()> {
        pipe.connect(session.parent)?;
        connected.store(true, Ordering::SeqCst);
        loop {
            let value = pipe.read()?;
            if !authenticated(&value, &session.token) { return Err("Authentication failed".into()); }
            let reply = state.lock().map_err(|_| "Core state unavailable")?.command(&value, &session.directory)
                .unwrap_or_else(|error| failure_reply(error.as_ref()));
            pipe.write(&reply)?;
            if value["op"] == "exit" { break; }
        }
        Ok(())
    })();
    if let Ok(mut core) = state.lock() { core.cleanup(); }
    result
}

pub fn dispatch() -> bool {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some("--core-helper") { return false; }
    if unsafe { super::IsUserAnAdmin() } == 0 { std::process::exit(2); }
    let result = Session::parse(&args[2..]).and_then(run);
    if result.is_err() { std::process::exit(2); }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Value { json!({"external-controller":"127.0.0.1:12345", "secret":"a".repeat(40), "mixed-port":17890}) }

    #[test]
    fn starts_real_core_from_python_generated_config_without_tun() {
        let root = super::super::project_root();
        let temporary = std::env::temp_dir().join(format!("clash-helper-integration-{}", uuid::Uuid::new_v4()));
        let runtime = temporary.join("runtime");
        fs::create_dir_all(&runtime).unwrap();
        let runtime = runtime.canonicalize().unwrap();
        // Exercise GeoIP loading with a canonical (verbatim on Windows) path,
        // not only listener startup. No UAC or TUN device is involved.
        fs::copy(root.join("bin/geodata/Country.mmdb"), runtime.join("Country.mmdb")).unwrap();
        let controller = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let controller_port = controller.local_addr().unwrap().port();
        let mixed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mixed_port = mixed.local_addr().unwrap().port();
        let script = r#"
import sys
from pathlib import Path
root=Path(sys.argv[1]); sys.path[:0]=[str(root),str(root/'vendor')]
from server.runtime import Runtime
directory=Path(sys.argv[2]); runtime=Runtime(directory.parent,data_dir=directory.parent)
runtime.controller_port=int(sys.argv[3]); runtime.secret='s'*43
payload=runtime.prepare({'config':{'proxies':[],'proxy-groups':[],'rules':['GEOIP,CN,DIRECT','MATCH,DIRECT']}},int(sys.argv[4]),False)
(directory/'candidate-integration.yaml').write_text(payload,encoding='utf-8')
tun=runtime.prepare({'config':{'proxies':[],'proxy-groups':[],'rules':['MATCH,DIRECT']}},int(sys.argv[4]),True)
(directory/'candidate-tun-validate-only.yaml').write_text(tun,encoding='utf-8')
"#;
        assert!(Command::new(super::super::paths::python()).args(["-I","-B","-c",script]).arg(&root).arg(&runtime)
            .arg(controller_port.to_string()).arg(mixed_port.to_string()).creation_flags(0x08000000).status().unwrap().success());
        drop(controller); drop(mixed);
        // Validate generated TUN YAML through the native parser, but never run
        // it: the integration core below always uses tun.enable=false.
        assert!(parse_controller(&fs::read_to_string(runtime.join("candidate-tun-validate-only.yaml")).unwrap()).is_ok());
        let mut core = Core::default();
        let result = core.start(&runtime, "candidate-integration.yaml");
        if result.is_ok() {
            let client = reqwest::blocking::Client::builder().no_proxy().timeout(Duration::from_millis(250)).build().unwrap();
            let until = Instant::now()+Duration::from_secs(4);
            let mut ready = false;
            while Instant::now()<until {
                if client.get(format!("http://127.0.0.1:{controller_port}/version")).bearer_auth("s".repeat(43)).send().is_ok_and(|response|response.status().is_success()) { ready=true; break; }
                thread::sleep(Duration::from_millis(50));
            }
            core.cleanup();
            assert!(ready,"Native core did not open its loopback controller");
        }
        assert!(result.is_ok(),"Native launch rejected a Runtime.prepare config: {result:?}");
        assert!(temporary.file_name().unwrap().to_string_lossy().starts_with("clash-helper-integration-"));
        fs::remove_dir_all(temporary).unwrap();
    }

    #[test]
    fn restricts_controller_and_extra_listeners() {
        assert!(controller(&config()).is_ok());
        for address in ["0.0.0.0:12345", "localhost:12345", "127.0.0.1:0", "127.0.0.1:65536", "127.0.0.1:+12345"] {
            let mut value = config(); value["external-controller"] = json!(address);
            assert!(controller(&value).is_err());
        }
        for port in [json!(true), json!(0), json!(65536), json!("17890")] {
            let mut value = config(); value["mixed-port"] = port;
            assert!(controller(&value).is_err());
        }
        for key in ["listeners", "external-controller-pipe", "external-ui", "socks-port", "iptables"] {
            let mut value = config(); value[key] = Value::Null;
            assert!(controller(&value).is_err());
        }
        let mut value = config(); value["secret"] = json!("a\n".repeat(20));
        assert!(controller(&value).is_err());
    }

    #[test]
    fn authenticates_exact_token_and_limits_operations_to_own_child() {
        let token = "a".repeat(64);
        assert!(authenticated(&json!({"token":token}), &token));
        assert!(!authenticated(&json!({"token":"b".repeat(64)}), &token));
        assert!(!authenticated(&json!({"token":"a".repeat(63)}), &token));
        let mut core = Core::default();
        assert_eq!(core.command(&json!({"op":"poll","pid":4}), Path::new(".")).unwrap()["code"], -1);
        assert!(core.command(&json!({"op":"execute","command":"anything"}), Path::new(".")).is_err());
    }

    #[test]
    fn startup_error_reply_exposes_stage_and_os_code_without_raw_paths() {
        let error = launch_error("HELPER_CORE_SPAWN", "内核启动失败", io::Error::from_raw_os_error(2));
        let reply = failure_reply(error.as_ref());
        assert_eq!(reply["code"], "HELPER_CORE_SPAWN");
        assert_eq!(reply["os_error"], 2);
        assert_eq!(reply["error"], "内核启动失败");
        let private: Box<dyn std::error::Error> = "private configuration secret".into();
        assert!(!failure_reply(private.as_ref()).to_string().contains("secret"));
    }

    #[test]
    fn rejects_candidate_traversal_and_reads_generated_yaml() {
        for name in ["../candidate-a.yaml", "candidate-a.yaml/other", "candidate-..\\x.yaml", "candidate-C:x.yaml", "active.yaml"] {
            assert!(candidate_path(Path::new("."), name).is_err());
        }
        let payload = "external-controller: 127.0.0.1:12345\nsecret: abcdefghijklmnopqrstuvwxyz0123456789\nmixed-port: 17890\nrules:\n  - MATCH,DIRECT\n";
        assert!(parse_controller(payload).is_ok());
        assert!(parse_controller(&(payload.to_string() + "listeners: null\n")).is_err());
        assert!(parse_controller(&(payload.to_string() + "mixed-port: 17891\n")).is_err());
        assert!(parse_controller(&(payload.to_string() + "rules: []\n")).is_err());
        let large = payload.to_string() + "proxies:\n" + &"  - {name: n, type: ss, server: example.invalid}\n".repeat(10000);
        assert!(parse_controller(&large).is_ok());
    }

    #[test]
    fn message_pipe_is_compatible_with_python_backend() {
        let name = format!(r"\\.\pipe\ClashStudio-{}00000000", uuid::Uuid::new_v4().simple());
        // Test-only Everyone ACL: the production path uses the backend user's SID.
        let pipe = Pipe::create(&name, "S-1-1-0").unwrap();
        let script = r#"
import json, os, sys
from multiprocessing.connection import Client
print(os.getpid(), flush=True)
with Client(sys.argv[1], family='AF_PIPE') as pipe:
    pipe.send_bytes(json.dumps({'token': 'a'*64, 'op':'ping'}).encode())
    assert json.loads(pipe.recv_bytes(65536)) == {'ok':True}
    pipe.send_bytes(json.dumps({'token': 'a'*64, 'op':'poll', 'pid':999}).encode())
    assert json.loads(pipe.recv_bytes(65536)) == {'ok':True, 'code':-1}
"#;
        let mut child = Command::new(super::super::paths::python()).args(["-I", "-B", "-c", script, &name])
            .creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::piped()).spawn().unwrap();
        // A Windows venv launcher can have a different PID from its interpreter.
        let mut pid_line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.take().unwrap()), &mut pid_line).unwrap();
        let pid = pid_line.trim().parse::<u32>().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker = thread::spawn(move || {
            let result = (|| -> Result<()> {
                pipe.connect(pid)?;
                let mut core = Core::default();
                for _ in 0..2 {
                    let value = pipe.read()?;
                    if !authenticated(&value, &"a".repeat(64)) { return Err("Invalid token".into()); }
                    pipe.write(&core.command(&value, Path::new("."))?)?;
                }
                Ok(())
            })();
            let _ = sender.send(result.map_err(|error| error.to_string()));
        });
        let result = receiver.recv_timeout(Duration::from_secs(8));
        if !matches!(&result, Ok(Ok(()))) { let _ = child.kill(); }
        assert!(matches!(&result, Ok(Ok(()))), "pipe exchange failed: {result:?}");
        assert!(child.wait().unwrap().success());
        worker.join().unwrap();
    }

    #[test]
    fn log_rotation_is_bounded_and_reopens_after_stop() {
        let directory = std::env::temp_dir().join(format!("clash-native-log-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("core.log");
        {
            let mut log = RotatingLog::open(path.clone()).unwrap();
            let chunk = vec![b'x'; LOG_BYTES as usize];
            for _ in 0..4 { log.write(&chunk).unwrap(); }
            log.write(b"tail").unwrap();
        }
        assert_eq!(fs::read(&path).unwrap(), b"tail");
        for name in ["core.log.1", "core.log.2"] { assert_eq!(directory.join(name).metadata().unwrap().len(), LOG_BYTES); }
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 3);
        let mut log = RotatingLog::open(path.clone()).unwrap(); log.write(b"-next").unwrap(); drop(log);
        assert_eq!(fs::read(&path).unwrap(), b"tail-next");
        for name in ["core.log", "core.log.1", "core.log.2"] { fs::remove_file(directory.join(name)).unwrap(); }
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn repeated_stops_only_target_the_managed_process() {
        // A harmless sleeping process exercises the native lifecycle, without
        // starting Mihomo, changing network settings or requesting UAC.
        for _ in 0..3 {
            let executable = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
                .join("System32/WindowsPowerShell/v1.0/powershell.exe");
            let mut child = Command::new(executable).args(["-NoProfile", "-NonInteractive", "-Command", "Start-Sleep -Seconds 30"])
                .creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
            let job = match super::super::BackendJob::attach(&child) {
                Ok(job) => job,
                Err(error) => { let _ = child.kill(); let _ = child.wait(); panic!("{error}"); }
            };
            let pid = child.id();
            let mut core = Core { process: Some(ManagedCore { child, _job:job, logger:None, address:String::new(), secret:String::new() }) };
            assert_eq!(core.command(&json!({"op":"stop", "pid":pid + 1}), Path::new(".")).unwrap()["code"], -1);
            assert!(core.process.as_mut().unwrap().child.try_wait().unwrap().is_none());
            assert!(core.command(&json!({"op":"stop", "pid":pid}), Path::new(".")).unwrap()["code"].is_number());
            core.cleanup();
            core.cleanup();
            assert!(core.process.is_none());
        }
    }
}
