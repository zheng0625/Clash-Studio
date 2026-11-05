use crate::error::{Error, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
pub fn stamp() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}
pub fn key() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
pub fn hash(data: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(data.as_ref()))
}
/// Rust canonicalization produces verbatim Windows paths. Mihomo's GeoData
/// loader appends forward-slash filenames, which Win32 rejects under `\\?\`.
/// Preserve the resolved location while using ordinary drive/UNC syntax at
/// process boundaries; filesystem containment checks still use canonical paths.
pub fn external_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let mut components = path.components();
        if let Some(Component::Prefix(prefix)) = components.next() {
            let mut normal = match prefix.kind() {
                Prefix::VerbatimDisk(drive) => PathBuf::from(format!("{}:\\", drive as char)),
                Prefix::VerbatimUNC(server, share) => {
                    let mut value = std::ffi::OsString::from(r"\\");
                    value.push(server);
                    value.push(r"\");
                    value.push(share);
                    value.push(r"\");
                    PathBuf::from(value)
                }
                _ => return path.to_path_buf(),
            };
            for component in components {
                if component != Component::RootDir {
                    normal.push(component.as_os_str());
                }
            }
            return normal;
        }
    }
    path.to_path_buf()
}
pub fn atomic(path: &Path, data: impl AsRef<[u8]>) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| Error::new(503, "无效数据路径"))?;
    fs::create_dir_all(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(data.as_ref())?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|e| Error::from(e.error))?;
    Ok(())
}
pub fn read_json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
pub fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    atomic(path, serde_json::to_vec_pretty(value)?)
}
pub fn command(binary: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(binary);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command.stdin(Stdio::null());
    command
}
pub fn output(command: &mut Command, timeout: Duration) -> Result<Output> {
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn()?;
    use std::io::Read;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let read = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.by_ref().take(1024 * 1024).read_to_end(&mut bytes);
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            bytes
        })
    };
    let out = read(Box::new(stdout));
    let err = read(Box::new(stderr));
    let deadline = Instant::now() + timeout;
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::new(504, "系统操作超时"));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Ok(Output {
        status: child.wait()?,
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
    })
}
pub fn decode(segment: &str) -> Result<String> {
    let mut bytes = Vec::new();
    let input = segment.as_bytes();
    let mut i = 0;
    while i < input.len() {
        if input[i] == b'%' {
            if i + 2 >= input.len() {
                return Err(Error::invalid("URL 编码无效"));
            }
            let s = std::str::from_utf8(&input[i + 1..i + 3])
                .map_err(|_| Error::invalid("URL 编码无效"))?;
            bytes.push(u8::from_str_radix(s, 16).map_err(|_| Error::invalid("URL 编码无效"))?);
            i += 3;
        } else {
            bytes.push(input[i]);
            i += 1;
        }
    }
    String::from_utf8(bytes).map_err(|_| Error::invalid("URL 编码无效"))
}
pub fn segment(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

pub fn free_mixed_port() -> Result<u16> {
    // Probe TCP and UDP together, outside Linux's usual ephemeral source range.
    // An ephemeral TCP-only allocation can conflict with a live UDP socket.
    for _ in 0..256 {
        let random = uuid::Uuid::new_v4();
        let port =
            20000 + (u16::from_le_bytes([random.as_bytes()[0], random.as_bytes()[1]]) % 12000);
        if let Ok(tcp) = std::net::TcpListener::bind(("127.0.0.1", port)) {
            if std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok() {
                drop(tcp);
                return Ok(port);
            }
        }
    }
    Err(Error::new(409, "未找到空闲的独立测速端口"))
}

pub fn bind_tcp_preflight(port: u16) -> std::io::Result<std::net::TcpListener> {
    // A released port can remain busy briefly (including a socket inherited
    // by a concurrent child until exec). Bound the retry; persistent conflicts
    // still fail, and the requested port is never silently changed.
    for attempt in 0..10 {
        match std::net::TcpListener::bind(("127.0.0.1", port)) {
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse && attempt < 9 => {
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tcp_preflight_retries_transient_but_rejects_persistent_conflicts() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert_eq!(bind_tcp_preflight(port).unwrap_err().kind(), std::io::ErrorKind::AddrInUse);
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            drop(listener);
        });
        let available = bind_tcp_preflight(port).unwrap();
        assert_eq!(available.local_addr().unwrap().port(), port);
        release.join().unwrap();
    }
    #[test]
    fn external_paths_preserve_location_and_unicode() {
        #[cfg(windows)]
        {
            for (input, expected) in [
                (r"\\?\D:\测试 空格\runtime", r"D:\测试 空格\runtime"),
                (r"\\?\UNC\server\共享\目录", r"\\server\共享\目录"),
                (r"D:\测试 空格\runtime", r"D:\测试 空格\runtime"),
            ] {
                assert_eq!(external_path(Path::new(input)), PathBuf::from(expected));
            }
        }
        #[cfg(not(windows))]
        assert_eq!(
            external_path(Path::new("/tmp/测试 空格/runtime")),
            PathBuf::from("/tmp/测试 空格/runtime")
        );
    }
}
