use crate::{
    error::{Error, Result},
    util,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Child,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, *},
    Storage::FileSystem::*,
    System::{JobObjects::*, Pipes::*, Registry::*, Threading::*},
    UI::Shell::ShellExecuteW,
};
fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain(Some(0)).collect()
}
struct Handle(HANDLE);
unsafe impl Send for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub struct Job {
    _handle: Handle,
}
unsafe impl Sync for Job {}
impl Job {
    pub fn attach(child: &Child) -> Result<Self> {
        use std::os::windows::io::AsRawHandle;
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(Error::new(503, "无法创建内核托管任务"));
            }
            let guard = Handle(handle);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of_val(&info) as u32,
            ) == 0
                || AssignProcessToJobObject(handle, child.as_raw_handle()) == 0
            {
                return Err(Error::new(503, "无法托管内核进程"));
            }
            Ok(Self { _handle: guard })
        }
    }
}
pub fn process_alive(pid: u32) -> bool {
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return false;
        }
        let result = WaitForSingleObject(handle, 0) == WAIT_TIMEOUT;
        CloseHandle(handle);
        result
    }
}
fn sid() -> Result<String> {
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(Error::new(503, "无法读取当前用户安全标识"));
        }
        let _guard = Handle(token);
        let mut size = 0;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut size);
        let mut buffer = vec![0u8; size as usize];
        if GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        ) == 0
        {
            return Err(Error::new(503, "无法读取当前用户安全标识"));
        }
        let user = &*(buffer.as_ptr() as *const TOKEN_USER);
        let mut string = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut string) == 0 {
            return Err(Error::new(503, "无法转换用户安全标识"));
        }
        let mut len = 0;
        while *string.add(len) != 0 {
            len += 1;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(string, len));
        LocalFree(string.cast());
        Ok(text)
    }
}
pub struct Elevation {
    root: PathBuf,
    data: PathBuf,
    connection: Option<Handle>,
    token: String,
}
impl Elevation {
    pub fn new(root: &Path, data: &Path) -> Self {
        Self {
            root: root.into(),
            data: data.into(),
            connection: None,
            token: String::new(),
        }
    }
    pub fn ready(&self) -> bool {
        self.connection.is_some()
    }
    pub fn ensure(&mut self) -> Result<()> {
        if self.ready()
            && self
                .rpc(json!({"op":"ping"}), Duration::from_secs(2))
                .is_ok()
        {
            return Ok(());
        }
        self.connection = None;
        self.token = format!("{}{}", util::key(), util::key());
        let pipe = format!(r"\\.\pipe\ClashStudio-{}{}", util::key(), &util::key()[..8]);
        let executable = std::env::var_os("CLASH_STUDIO_NATIVE_HELPER")
            .map(PathBuf::from)
            .unwrap_or(std::env::current_exe()?);
        if !executable.is_absolute() || !executable.is_file() {
            return Err(Error::new(503, "主程序管理员入口不可用"));
        }
        let data = self.data.canonicalize()?;
        let args = format!(
            "--core-helper \"{}\" {} {} {} \"{}\"",
            pipe,
            self.token,
            std::process::id(),
            sid()?,
            data.display()
        );
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                wide("runas").as_ptr(),
                wide(executable).as_ptr(),
                wide(args).as_ptr(),
                wide(&self.root).as_ptr(),
                0,
            )
        } as isize;
        if result <= 32 {
            return Err(Error::new(
                409,
                "管理员授权已取消或助手未能启动，原模式保持不变",
            ));
        }
        let deadline = Instant::now() + Duration::from_secs(25);
        while Instant::now() < deadline {
            unsafe {
                if WaitNamedPipeW(wide(&pipe).as_ptr(), 200) != 0 {
                    let handle = CreateFileW(
                        wide(&pipe).as_ptr(),
                        GENERIC_READ | GENERIC_WRITE,
                        0,
                        std::ptr::null(),
                        OPEN_EXISTING,
                        0,
                        std::ptr::null_mut(),
                    );
                    if handle != INVALID_HANDLE_VALUE {
                        let mode = PIPE_READMODE_MESSAGE;
                        if SetNamedPipeHandleState(
                            handle,
                            &mode,
                            std::ptr::null(),
                            std::ptr::null(),
                        ) != 0
                        {
                            self.connection = Some(Handle(handle));
                            if self
                                .rpc(json!({"op":"ping"}), Duration::from_secs(2))
                                .is_ok()
                            {
                                return Ok(());
                            }
                        } else {
                            CloseHandle(handle);
                        }
                    }
                }
            }
            self.connection = None;
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(Error::new(504, "管理员助手连接超时，原模式保持不变"))
    }
    fn rpc(&mut self, mut message: Value, timeout: Duration) -> Result<Value> {
        message["token"] = json!(self.token);
        let handle = self
            .connection
            .as_ref()
            .ok_or_else(|| Error::new(409, "管理员助手未连接，请重新申请权限"))?
            .0;
        let result = (|| {
            let bytes = serde_json::to_vec(&message)?;
            let mut count = 0;
            unsafe {
                if WriteFile(
                    handle,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                    &mut count,
                    std::ptr::null_mut(),
                ) == 0
                    || count as usize != bytes.len()
                {
                    return Err(Error::new(502, "管理员助手写入失败"));
                }
            }
            let deadline = Instant::now() + timeout;
            loop {
                let mut available = 0;
                unsafe {
                    if PeekNamedPipe(
                        handle,
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null_mut(),
                        &mut available,
                        std::ptr::null_mut(),
                    ) == 0
                    {
                        return Err(Error::new(502, "管理员助手连接已断开"));
                    }
                }
                if available > 0 {
                    break;
                }
                if Instant::now() >= deadline {
                    return Err(Error::new(504, "管理员助手响应超时"));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let mut bytes = vec![0u8; 65536];
            unsafe {
                if ReadFile(
                    handle,
                    bytes.as_mut_ptr(),
                    bytes.len() as u32,
                    &mut count,
                    std::ptr::null_mut(),
                ) == 0
                {
                    return Err(Error::new(502, "管理员助手读取失败"));
                }
            }
            let reply: Value = serde_json::from_slice(&bytes[..count as usize])?;
            if reply["ok"] != true {
                return Err(Error::fields(
                    502,
                    json!({"message":reply["error"].as_str().unwrap_or("管理员助手操作失败"),"code":reply["code"].as_str().unwrap_or("HELPER_OPERATION"),"os_error":reply["os_error"]}),
                ));
            }
            Ok(reply)
        })();
        if result
            .as_ref()
            .is_err_and(|e: &Error| e.status == 504 || e.detail.is_string())
        {
            self.connection = None;
        }
        result
    }
    pub fn launch(&mut self, candidate: &Path) -> Result<u32> {
        self.ensure()?;
        Ok(self.rpc(json!({"op":"start","candidate":candidate.file_name().and_then(|v|v.to_str()).ok_or_else(||Error::invalid("配置文件名无效"))?}),Duration::from_secs(12))?["pid"].as_u64().ok_or_else(||Error::new(502,"助手未返回内核 PID"))?as u32)
    }
    pub fn poll(&mut self, pid: u32) -> bool {
        if process_alive(pid) {
            return true;
        }
        self.rpc(json!({"op":"poll","pid":pid}), Duration::from_secs(1))
            .is_ok_and(|v| v["code"].is_null())
    }
    pub fn stop(&mut self, pid: u32) -> Result<()> {
        self.rpc(json!({"op":"stop","pid":pid}), Duration::from_secs(8))?;
        Ok(())
    }
    pub fn close(&mut self) {
        if self.ready() {
            let _ = self.rpc(json!({"op":"exit"}), Duration::from_secs(1));
        }
        self.connection = None;
    }
}
impl Drop for Elevation {
    fn drop(&mut self) {
        self.close();
    }
}
struct Registry(HKEY);
impl Registry {
    fn open() -> Result<Self> {
        let mut handle = std::ptr::null_mut();
        if unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings").as_ptr(),
                0,
                KEY_READ | KEY_SET_VALUE,
                &mut handle,
            )
        } != 0
        {
            return Err(Error::new(503, "无法读取 Windows 系统代理"));
        }
        Ok(Self(handle))
    }
    fn get(&self, name: &str) -> Result<Value> {
        let mut kind = 0;
        let mut size = 0;
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                wide(name).as_ptr(),
                std::ptr::null(),
                &mut kind,
                std::ptr::null_mut(),
                &mut size,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(Value::Null);
        }
        if status != 0 || size > 65536 {
            return Err(Error::new(503, "系统代理注册表读取失败"));
        }
        let mut bytes = vec![0u8; size as usize];
        if unsafe {
            RegQueryValueExW(
                self.0,
                wide(name).as_ptr(),
                std::ptr::null(),
                &mut kind,
                bytes.as_mut_ptr(),
                &mut size,
            )
        } != 0
        {
            return Err(Error::new(503, "系统代理注册表读取失败"));
        }
        let value = if kind == REG_DWORD && bytes.len() >= 4 {
            json!(u32::from_le_bytes(bytes[..4].try_into().unwrap()))
        } else if kind == REG_SZ || kind == REG_EXPAND_SZ {
            let words = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| u16::from_le_bytes([v[0], v[1]]))
                .take_while(|v| *v != 0)
                .collect::<Vec<_>>();
            json!(String::from_utf16_lossy(&words))
        } else {
            return Err(Error::new(409, "不支持的系统代理注册表类型，未修改原设置"));
        };
        Ok(json!([value, kind]))
    }
    fn set(&self, name: &str, value: &Value) -> Result<()> {
        let result = if value.is_null() {
            unsafe { RegDeleteValueW(self.0, wide(name).as_ptr()) }
        } else {
            let kind = value[1]
                .as_u64()
                .ok_or_else(|| Error::invalid("代理备份类型无效"))? as u32;
            let bytes = if kind == REG_DWORD {
                value[0]
                    .as_u64()
                    .ok_or_else(|| Error::invalid("代理备份无效"))?
                    .to_le_bytes()[..4]
                    .to_vec()
            } else if kind == REG_SZ || kind == REG_EXPAND_SZ {
                wide(
                    value[0]
                        .as_str()
                        .ok_or_else(|| Error::invalid("代理备份无效"))?,
                )
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect()
            } else {
                return Err(Error::invalid("代理备份类型无效"));
            };
            unsafe {
                RegSetValueExW(
                    self.0,
                    wide(name).as_ptr(),
                    0,
                    kind,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                )
            }
        };
        if result != 0 && result != ERROR_FILE_NOT_FOUND {
            return Err(Error::new(503, "系统代理写入失败，保留恢复备份"));
        }
        Ok(())
    }
}
impl Drop for Registry {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
fn notify() {
    unsafe {
        use windows_sys::Win32::Networking::WinInet::*;
        InternetSetOptionW(
            std::ptr::null_mut(),
            INTERNET_OPTION_SETTINGS_CHANGED,
            std::ptr::null_mut(),
            0,
        );
        InternetSetOptionW(
            std::ptr::null_mut(),
            INTERNET_OPTION_REFRESH,
            std::ptr::null_mut(),
            0,
        );
    }
}
pub fn proxy_status(path: &Path) -> Result<Value> {
    let registry = Registry::open()?;
    let enable = registry.get("ProxyEnable")?;
    let server = registry.get("ProxyServer")?;
    let backup = if path.exists() {
        util::read_json(path)?
    } else {
        Value::Null
    };
    Ok(
        json!({"supported":true,"enabled":enable[0]==1,"server":server[0].as_str().unwrap_or(""),"owned":!backup.is_null()&&enable[0]==1&&server[0]==backup["applied"]}),
    )
}
pub fn proxy_enable(path: &Path, port: u16) -> Result<()> {
    let registry = Registry::open()?;
    let previous = json!({"ProxyEnable":registry.get("ProxyEnable")?,"ProxyServer":registry.get("ProxyServer")?});
    let applied = format!("127.0.0.1:{port}");
    util::write_json(path, &json!({"values":previous,"applied":applied}))?;
    if let Err(error) = registry
        .set("ProxyServer", &json!([applied, REG_SZ]))
        .and_then(|_| registry.set("ProxyEnable", &json!([1, REG_DWORD])))
    {
        util::write_json(
            path,
            &json!({"values":previous,"applied":applied,"restoring":true}),
        )?;
        let mut restored = true;
        for name in ["ProxyServer", "ProxyEnable"] {
            if registry.set(name, &previous[name]).is_err() {
                restored = false;
            }
        }
        notify();
        if restored {
            let _ = fs::remove_file(path);
        }
        return Err(error);
    }
    notify();
    Ok(())
}
pub fn proxy_restore(path: &Path) -> Result<Value> {
    let mut backup = util::read_json(path)?;
    let registry = Registry::open()?;
    let current = json!({"ProxyEnable":registry.get("ProxyEnable")?,"ProxyServer":registry.get("ProxyServer")?});
    let applied = json!({"ProxyEnable":[1,REG_DWORD],"ProxyServer":[backup["applied"],REG_SZ]});
    if (current != applied && backup["restoring"] != true)
        || ["ProxyServer", "ProxyEnable"]
            .iter()
            .any(|key| current[*key] != applied[*key] && current[*key] != backup["values"][*key])
    {
        return Ok(
            json!({"restored":false,"reason":"系统代理已被其他程序更改，未覆盖；保留备份供手动检查"}),
        );
    }
    backup["restoring"] = json!(true);
    util::write_json(path, &backup)?;
    for name in ["ProxyServer", "ProxyEnable"] {
        registry.set(name, &backup["values"][name])?;
    }
    notify();
    fs::remove_file(path)?;
    Ok(json!({"restored":true}))
}
