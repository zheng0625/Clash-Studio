use crate::{
    error::{Error, Result},
    util,
};
use serde_json::{json, Value};
#[cfg(not(windows))]
use std::fs;
use std::{
    path::{Path, PathBuf},
    process::Child,
    time::Duration,
};
#[cfg(windows)]
#[path = "platform_windows.rs"]
mod windows;
#[cfg(windows)]
pub use windows::{Elevation, Job};
pub fn info() -> Value {
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "macos"
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        std::env::consts::ARCH
    };
    json!({"os":os,"arch":arch,"id":format!("{os}-{arch}"),"capabilities":{"system_proxy":cfg!(windows)||gnome_available(),"tun":cfg!(any(windows,target_os="linux")),"elevation":cfg!(any(windows,target_os="linux")),"autostart":cfg!(any(windows,target_os="linux")),"core":true}})
}
pub fn binary(root: &Path) -> PathBuf {
    root.join("bin")
        .join(if cfg!(all(windows, target_arch = "x86_64")) {
            "mihomo-windows-amd64-compatible.exe".into()
        } else {
            format!(
                "mihomo-{}-{}{}",
                if cfg!(target_os = "macos") {
                    "darwin"
                } else {
                    std::env::consts::OS
                },
                if cfg!(target_arch = "x86_64") {
                    "amd64"
                } else {
                    "arm64"
                },
                if cfg!(windows) { ".exe" } else { "" }
            )
        })
}
pub fn is_admin() -> bool {
    #[cfg(windows)]
    {
        unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
    }
    #[cfg(not(windows))]
    {
        unsafe { libc::geteuid() == 0 }
    }
}
pub fn parent_alive(pid: u32) -> bool {
    if pid == 0 {
        return true;
    }
    #[cfg(windows)]
    {
        windows::process_alive(pid)
    }
    #[cfg(not(windows))]
    {
        unsafe { libc::kill(pid as i32, 0) == 0 }
    }
}
pub fn other_cores(own: u32) -> Vec<String> {
    let system = sysinfo::System::new_all();
    system
        .processes()
        .iter()
        .filter_map(|(pid, p)| {
            let name = p.name().to_string_lossy();
            let lower = name.to_lowercase();
            if pid.as_u32() != own
                && p.parent().map(|p| p.as_u32()) != Some(own)
                && ["mihomo", "clash-meta", "clash-core"]
                    .iter()
                    .any(|s| lower.starts_with(s))
                && p.status() != sysinfo::ProcessStatus::Zombie
            {
                Some(format!("{name} (PID {})", pid.as_u32()))
            } else {
                None
            }
        })
        .collect()
}
pub fn spawn_core(
    binary: &Path,
    directory: &Path,
    candidate: &Path,
    executable: &Path,
) -> Result<Child> {
    let normal_directory = util::external_path(directory);
    let directory = normal_directory.as_path();
    let normal_candidate = util::external_path(candidate);
    let candidate = normal_candidate.as_path();
    let mut command = if cfg!(target_os = "linux") {
        let mut c = util::command(executable);
        c.arg("--core-watchdog")
            .arg(std::process::id().to_string())
            .arg(binary)
            .arg(directory)
            .arg(candidate);
        c
    } else {
        let mut c = util::command(binary);
        c.arg("-d").arg(directory).arg("-f").arg(candidate);
        c
    };
    command
        .current_dir(binary.parent().unwrap_or(directory))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    Ok(command.spawn()?)
}
/// Same executable, dispatched before WebView; no interpreter or shell wrapper.
pub fn watchdog(args: &[String]) -> Result<()> {
    if args.len() != 4 {
        return Err(Error::invalid("内核托管参数无效"));
    }
    let parent = args[0]
        .parse()
        .map_err(|_| Error::invalid("内核父进程无效"))?;
    if !parent_alive(parent) {
        return Ok(());
    }
    let mut child = util::command(&args[1])
        .args(["-d", &args[2], "-f", &args[3]])
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .spawn()?;
    #[cfg(target_os = "linux")]
    {
        unsafe {
            libc::signal(
                libc::SIGTERM,
                watchdog_signal as *const () as libc::sighandler_t,
            );
            libc::signal(
                libc::SIGINT,
                watchdog_signal as *const () as libc::sighandler_t,
            );
        }
    }
    loop {
        if child.try_wait()?.is_some() {
            return Ok(());
        }
        if !parent_alive(parent) || WATCHDOG_STOP.load(std::sync::atomic::Ordering::SeqCst) {
            terminate(&mut child, Duration::from_secs(6));
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
static WATCHDOG_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(target_os = "linux")]
extern "C" fn watchdog_signal(_: i32) {
    WATCHDOG_STOP.store(true, std::sync::atomic::Ordering::SeqCst);
}
pub fn terminate(child: &mut Child, timeout: Duration) {
    #[cfg(unix)]
    unsafe {
        libc::kill(child.id() as i32, libc::SIGTERM);
    }
    #[cfg(windows)]
    {
        let _ = child.kill();
    }
    let deadline = std::time::Instant::now() + timeout;
    while child.try_wait().ok().flatten().is_none() {
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = child.wait();
}
#[cfg(not(windows))]
pub struct Job;
#[cfg(not(windows))]
impl Job {
    pub fn attach(_: &Child) -> Result<Self> {
        Ok(Self)
    }
}
#[cfg(not(windows))]
pub struct Elevation {
    binary: PathBuf,
}
#[cfg(not(windows))]
impl Elevation {
    pub fn new(root: &Path, _: &Path) -> Self {
        Self {
            binary: binary(root),
        }
    }
    pub fn ready(&self) -> bool {
        if is_admin() {
            return true;
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::ffi::OsStrExt;
            let path = match std::ffi::CString::new(self.binary.as_os_str().as_bytes()) {
                Ok(p) => p,
                Err(_) => return false,
            };
            let mut bytes = [0u8; 24];
            let len = unsafe {
                libc::getxattr(
                    path.as_ptr(),
                    c"security.capability".as_ptr(),
                    bytes.as_mut_ptr().cast(),
                    bytes.len(),
                )
            };
            if len == 20 || len == 24 {
                let flags = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
                let permitted = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
                return flags & 1 != 0 && permitted & 0x3400 == 0x3400;
            }
        }
        false
    }
    pub fn ensure(&mut self) -> Result<()> {
        if self.ready() {
            return Ok(());
        }
        if !cfg!(target_os = "linux") {
            return Err(Error::new(501, "此平台没有 TUN 授权实现"));
        }
        if !Path::new("/dev/net/tun").exists() || !self.binary.is_file() {
            return Err(Error::new(503, "缺少 Linux TUN 设备或随附内核"));
        }
        let setcap = ["/usr/sbin/setcap", "/sbin/setcap"]
            .iter()
            .find(|p| Path::new(p).is_file())
            .ok_or_else(|| Error::new(503, "请安装 polkit 和 libcap2-bin"))?;
        let result = util::output(
            util::command("/usr/bin/pkexec")
                .args([
                    "--disable-internal-agent",
                    setcap,
                    "cap_net_admin,cap_net_raw,cap_net_bind_service=+ep",
                ])
                .arg(&self.binary),
            Duration::from_secs(90),
        )?;
        if !result.status.success() || !self.ready() {
            return Err(Error::new(
                409,
                "Linux TUN 授权已取消或未生效，请检查桌面 polkit 认证代理",
            ));
        }
        Ok(())
    }
    pub fn launch(&mut self, _: &Path) -> Result<u32> {
        Err(Error::new(501, "此平台不使用 Windows 管道助手"))
    }
    pub fn poll(&mut self, _: u32) -> bool {
        false
    }
    pub fn stop(&mut self, _: u32) -> Result<()> {
        Ok(())
    }
    pub fn close(&mut self) {}
}

pub struct Proxy {
    path: PathBuf,
    lock: std::sync::Mutex<()>,
}
impl Proxy {
    pub fn new(data: &Path) -> Self {
        Self {
            path: data.join("system-proxy-backup.json"),
            lock: std::sync::Mutex::new(()),
        }
    }
    pub fn has_backup(&self) -> bool {
        self.path.exists()
    }
    pub fn status(&self) -> Result<Value> {
        let _guard = self.lock.lock().unwrap();
        self.status_locked()
    }
    fn status_locked(&self) -> Result<Value> {
        #[cfg(windows)]
        {
            windows::proxy_status(&self.path)
        }
        #[cfg(not(windows))]
        {
            if !gnome_available() {
                return Ok(json!({"supported":false,"owned":false,"enabled":false,"server":""}));
            }
            let current = gnome_read()?;
            let backup = if self.path.exists() {
                util::read_json(&self.path)?
            } else {
                Value::Null
            };
            let enabled = current["org.gnome.system.proxy/mode"] == "'manual'";
            Ok(
                json!({"supported":true,"enabled":enabled,"owned":!backup.is_null()&&current==backup["applied"],"server":if enabled{format!("{}:{}",current["org.gnome.system.proxy.http/host"].as_str().unwrap_or("").trim_matches('\''),current["org.gnome.system.proxy.http/port"].as_str().unwrap_or(""))}else{String::new()}}),
            )
        }
    }
    pub fn enable(&self, port: u16) -> Result<Value> {
        let _guard = self.lock.lock().unwrap();
        if self.path.exists() {
            if self.status_locked()?["owned"] != true {
                return Err(Error::new(409, "系统代理已被其他程序更改，已保留备份"));
            }
            let backup = util::read_json(&self.path)?;
            if backup["applied"] == format!("127.0.0.1:{port}")
                || backup["applied"]["org.gnome.system.proxy.http/port"]
                    .as_str()
                    .and_then(|p| p.parse::<u16>().ok())
                    == Some(port)
            {
                return self.status_locked();
            }
            self.restore_locked()?;
        }
        #[cfg(windows)]
        {
            windows::proxy_enable(&self.path, port)?;
        }
        #[cfg(not(windows))]
        {
            if !gnome_available() {
                return Err(Error::new(501, "当前桌面不支持 GNOME 系统代理"));
            }
            let previous = gnome_read()?;
            let mut applied = previous.clone();
            applied["org.gnome.system.proxy/mode"] = json!("'manual'");
            applied["org.gnome.system.proxy/use-same-proxy"] = json!("true");
            applied["org.gnome.system.proxy.http/enabled"] = json!("true");
            applied["org.gnome.system.proxy.http/use-authentication"] = json!("false");
            for scheme in ["http", "https", "socks"] {
                applied[format!("org.gnome.system.proxy.{scheme}/host")] = json!("'127.0.0.1'");
                applied[format!("org.gnome.system.proxy.{scheme}/port")] = json!(port.to_string());
            }
            util::write_json(
                &self.path,
                &json!({"adapter":"gnome","values":previous,"applied":applied}),
            )?;
            let keys = gnome_keys();
            let mut changed = Vec::new();
            for key in keys
                .iter()
                .filter(|k| k.as_str() != "org.gnome.system.proxy/mode")
                .chain(
                    keys.iter()
                        .filter(|k| k.as_str() == "org.gnome.system.proxy/mode"),
                )
            {
                changed.push(key);
                if let Err(e) = gnome_write(key, applied[key].as_str().unwrap()) {
                    let mut recovered = true;
                    for key in changed.iter().rev() {
                        if gnome_write(key, previous[key.as_str()].as_str().unwrap()).is_err() {
                            recovered = false;
                        }
                    }
                    if recovered {
                        let _ = fs::remove_file(&self.path);
                    }
                    return Err(e);
                }
            }
        }
        self.status_locked()
    }
    pub fn restore(&self) -> Result<Value> {
        let _guard = self.lock.lock().unwrap();
        self.restore_locked()
    }
    fn restore_locked(&self) -> Result<Value> {
        if !self.path.exists() {
            return Ok(json!({"restored":false,"reason":"没有待恢复的代理设置"}));
        }
        #[cfg(windows)]
        {
            windows::proxy_restore(&self.path)
        }
        #[cfg(not(windows))]
        {
            let mut backup = util::read_json(&self.path)?;
            if backup["adapter"] != "gnome" {
                return Err(Error::new(409, "代理备份属于另一平台，已保留"));
            }
            let current = gnome_read()?;
            let changed = current
                .as_object()
                .unwrap()
                .iter()
                .any(|(k, v)| v != &backup["applied"][k] && v != &backup["values"][k]);
            if changed || (current != backup["applied"] && backup["restoring"] != true) {
                return Ok(
                    json!({"restored":false,"reason":"系统代理已被其他程序更改，未覆盖；保留备份供手动检查"}),
                );
            }
            backup["restoring"] = json!(true);
            util::write_json(&self.path, &backup)?;
            gnome_write("org.gnome.system.proxy/mode", "'none'")?;
            for (key, value) in backup["values"].as_object().unwrap() {
                if key != "org.gnome.system.proxy/mode" {
                    gnome_write(
                        key,
                        value
                            .as_str()
                            .ok_or_else(|| Error::invalid("代理备份无效"))?,
                    )?;
                }
            }
            gnome_write(
                "org.gnome.system.proxy/mode",
                backup["values"]["org.gnome.system.proxy/mode"]
                    .as_str()
                    .unwrap_or("'none'"),
            )?;
            fs::remove_file(&self.path)?;
            Ok(json!({"restored":true}))
        }
    }
}
fn gnome_command(args: &[&str]) -> Result<String> {
    let mut command = util::command("gsettings");
    command.args(args);
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        let runtime = std::env::var("XDG_RUNTIME_DIR")
            .unwrap_or_else(|_| format!("/run/user/{}", unsafe { libc_uid() }));
        if Path::new(&runtime).join("bus").exists() {
            command.env(
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={runtime}/bus"),
            );
        }
    }
    let result = util::output(&mut command, Duration::from_secs(4))?;
    if !result.status.success() {
        return Err(Error::new(503, "GNOME 代理设置不可用"));
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().into())
}
unsafe fn libc_uid() -> u32 {
    #[cfg(unix)]
    {
        unsafe { libc::getuid() }
    }
    #[cfg(not(unix))]
    {
        0
    }
}
fn gnome_available() -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_lowercase();
    if !desktop.is_empty()
        && !["gnome", "ubuntu", "unity"]
            .iter()
            .any(|s| desktop.contains(s))
    {
        return false;
    }
    gnome_command(&["writable", "org.gnome.system.proxy", "mode"]).is_ok_and(|v| v == "true")
}
#[cfg(not(windows))]
fn gnome_keys() -> Vec<String> {
    let mut keys = vec![
        "org.gnome.system.proxy/mode".into(),
        "org.gnome.system.proxy/use-same-proxy".into(),
        "org.gnome.system.proxy.http/enabled".into(),
        "org.gnome.system.proxy.http/use-authentication".into(),
    ];
    for scheme in ["http", "https", "socks"] {
        for key in ["host", "port"] {
            keys.push(format!("org.gnome.system.proxy.{scheme}/{key}"));
        }
    }
    keys
}
#[cfg(not(windows))]
fn gnome_read() -> Result<Value> {
    let mut value = json!({});
    for key in gnome_keys() {
        let (schema, name) = key.rsplit_once('/').unwrap();
        value[&key] = json!(gnome_command(&["get", schema, name])?);
    }
    Ok(value)
}
#[cfg(not(windows))]
fn gnome_write(key: &str, value: &str) -> Result<()> {
    let (schema, name) = key.rsplit_once('/').unwrap();
    gnome_command(&["set", schema, name, value])?;
    if gnome_command(&["get", schema, name])? != value {
        return Err(Error::new(502, "GNOME 代理设置未确认"));
    }
    Ok(())
}
