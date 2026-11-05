use crate::{
    error::{Error, Result},
    runtime::Runtime,
    util,
};
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
pub const FILES: [(&str, &str); 4] = [
    ("Country.mmdb", "country.mmdb"),
    ("geoip.dat", "geoip.dat"),
    ("geosite.dat", "geosite.dat"),
    ("ASN.mmdb", "GeoLite2-ASN.mmdb"),
];
pub fn seed(root: &Path, directory: &Path) -> Result<()> {
    let bundled = root.join("bin/geodata");
    let path = bundled.join("source.json");
    if !path.is_file() {
        return Ok(());
    }
    let bytes = fs::read(path)?;
    let metadata: Value =
        serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes))?;
    for (name, _) in FILES {
        let destination = directory.join(name);
        let source = bundled.join(name);
        if destination.exists() || !source.is_file() {
            continue;
        }
        let expected = crate::config::array(&metadata["files"])
            .iter()
            .find(|v| v["name"] == name)
            .and_then(|v| v["sha256"].as_str());
        if let Some(expected) = expected {
            let bytes = fs::read(source)?;
            if util::hash(&bytes) != expected {
                return Err(Error::new(503, "随附规则数据库摘要不匹配"));
            }
            util::atomic(&destination, bytes)?;
        }
    }
    Ok(())
}

pub struct GeoUpdater {
    runtime: Arc<Runtime>,
    state: Mutex<Value>,
    cancelled: AtomicBool,
}
impl GeoUpdater {
    pub fn new(runtime: Arc<Runtime>) -> Arc<Self> {
        Arc::new(Self {
            runtime,
            state: Mutex::new(
                json!({"busy":false,"phase":"idle","completed":0,"total":4,"file":"","message":""}),
            ),
            cancelled: AtomicBool::new(false),
        })
    }
    pub fn busy(&self) -> bool {
        self.state.lock().unwrap()["busy"] == true
    }
    pub fn status(&self) -> Value {
        let mut state = self.state.lock().unwrap().clone();
        state["files"]=json!(FILES.iter().map(|(name,_)|{let metadata=fs::metadata(self.runtime.directory.join(name)).ok();json!({"name":name,"installed":metadata.is_some(),"bytes":metadata.as_ref().map(|m|m.len()).unwrap_or(0),"updated_at":metadata.and_then(|m|m.modified().ok()).map(|t|chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339()).unwrap_or_default()})}).collect::<Vec<_>>());
        state
    }
    pub fn cancel(&self) -> Value {
        self.cancelled.store(true, Ordering::SeqCst);
        self.status()
    }
    pub fn start(self: &Arc<Self>) -> Result<Value> {
        let _guard = self.runtime.lifecycle.lock().unwrap();
        if self.runtime.alive() {
            return Err(Error::new(409, "请先停止主内核，再更新 GeoData"));
        }
        {
            let mut state = self.state.lock().unwrap();
            if state["busy"] == true {
                return Err(Error::new(409, "GeoData 更新已在进行"));
            }
            *state = json!({"busy":true,"phase":"downloading","completed":0,"total":4,"file":"","message":"正在从上游 CDN 下载并校验"});
        }
        self.cancelled.store(false, Ordering::SeqCst);
        let this = self.clone();
        if std::thread::Builder::new()
            .name("geodata-update".into())
            .spawn(move || this.run())
            .is_err()
        {
            self.state.lock().unwrap()["busy"] = json!(false);
            return Err(Error::new(503, "GeoData 任务无法启动"));
        }
        Ok(self.status())
    }
    fn check(&self) -> Result<()> {
        if self.cancelled.load(Ordering::SeqCst) {
            return Err(Error::new(409, "更新已取消"));
        }
        Ok(())
    }
    fn download(
        &self,
        client: &reqwest::blocking::Client,
        url: &str,
        limit: usize,
    ) -> Result<Vec<u8>> {
        self.check()?;
        let mut response = client
            .get(url)
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .map_err(|_| Error::new(502, "数据库下载失败"))?;
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 65536];
        loop {
            self.check()?;
            let count = response
                .read(&mut buffer)
                .map_err(|_| Error::new(502, "数据库下载中断"))?;
            if count == 0 {
                break;
            }
            if bytes.len() + count > limit {
                return Err(Error::new(413, "数据库超过下载限制"));
            }
            bytes.extend_from_slice(&buffer[..count]);
        }
        Ok(bytes)
    }
    fn run(&self) {
        self.run_sources(&[
            "https://testingcf.jsdelivr.net/gh/MetaCubeX/meta-rules-dat@release/",
            "https://cdn.jsdelivr.net/gh/MetaCubeX/meta-rules-dat@release/",
        ]);
    }
    fn run_sources(&self, sources: &[&str]) {
        let staging = self.runtime.data.join("geodata-updates").join(util::key());
        let mut installed: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
        let mut rollback_ok = true;
        let result = (|| -> Result<()> {
            fs::create_dir_all(&staging)?;
            let client = reqwest::blocking::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(90))
                .connect_timeout(Duration::from_secs(8))
                .build()
                .map_err(|_| Error::new(503, "下载客户端初始化失败"))?;
            let mut metadata = Vec::new();
            for (index, (name, remote)) in FILES.iter().enumerate() {
                self.state.lock().unwrap()["file"] = json!(name);
                let mut downloaded = None;
                for base in sources {
                    let attempt = (|| -> Result<_> {
                        let checksum =
                            self.download(&client, &format!("{base}{remote}.sha256sum"), 16384)?;
                        let checksum = String::from_utf8_lossy(&checksum);
                        let expected = checksum
                            .split(|c: char| !c.is_ascii_hexdigit())
                            .find(|s| s.len() == 64)
                            .ok_or_else(|| Error::new(502, "数据库摘要无效"))?;
                        let bytes =
                            self.download(&client, &format!("{base}{remote}"), 64 * 1024 * 1024)?;
                        let hash = util::hash(&bytes);
                        if !hash.eq_ignore_ascii_case(expected) || bytes.len() < 1024 {
                            return Err(Error::new(502, "数据库摘要不匹配"));
                        }
                        if name.ends_with(".mmdb")
                            && !bytes[bytes.len().saturating_sub(131072)..]
                                .windows(14)
                                .any(|w| w == b"\xab\xcd\xefMaxMind.com")
                        {
                            return Err(Error::new(502, "MMDB 格式无效"));
                        }
                        util::atomic(&staging.join(name), &bytes)?;
                        Ok(
                            json!({"name":name,"sha256":hash,"bytes":bytes.len(),"url":format!("{base}{remote}")}),
                        )
                    })();
                    if let Ok(value) = attempt {
                        downloaded = Some(value);
                        break;
                    }
                    self.check()?;
                }
                metadata
                    .push(downloaded.ok_or_else(|| Error::new(502, "数据库下载或摘要校验失败"))?);
                self.state.lock().unwrap()["completed"] = json!(index + 1);
            }
            self.check()?;
            let manifest = json!({"origin":"MetaCubeX/meta-rules-dat documented CDN; SHA-256 sidecars verified","updated_at":util::stamp(),"files":metadata});
            util::write_json(&staging.join("source.json"), &manifest)?;
            let _guard = self.runtime.lifecycle.lock().unwrap();
            self.check()?;
            if self.runtime.alive() {
                return Err(Error::new(409, "主内核运行中，未替换数据库"));
            }
            self.state.lock().unwrap()["phase"] = json!("installing");
            for directory in [
                self.runtime.root.join("bin/geodata"),
                self.runtime.directory.clone(),
            ] {
                for (name, _) in FILES {
                    let destination = directory.join(name);
                    let previous = if destination.exists() {
                        {
                            let backup = staging.join(format!("backup-{}", installed.len()));
                            fs::copy(&destination, &backup)?;
                            Some(backup)
                        }
                    } else {
                        None
                    };
                    installed.push((destination.clone(), previous));
                    util::atomic(&destination, fs::read(staging.join(name))?)?;
                }
            }
            let destination = self.runtime.root.join("bin/geodata/source.json");
            let previous = if destination.exists() {
                {
                    let backup = staging.join(format!("backup-{}", installed.len()));
                    fs::copy(&destination, &backup)?;
                    Some(backup)
                }
            } else {
                None
            };
            installed.push((destination.clone(), previous));
            util::write_json(&destination, &manifest)?;
            Ok(())
        })();
        if result.is_err() {
            for (destination, previous) in installed.iter().rev() {
                let result = match previous {
                    Some(backup) => fs::read(backup)
                        .map_err(Error::from)
                        .and_then(|bytes| util::atomic(destination, bytes)),
                    None => {
                        if destination.exists() {
                            fs::remove_file(destination).map_err(Into::into)
                        } else {
                            Ok(())
                        }
                    }
                };
                if result.is_err() {
                    rollback_ok = false;
                }
            }
        }
        {
            let mut state = self.state.lock().unwrap();
            state["phase"] = json!(if result.is_ok() {
                "done"
            } else if self.cancelled.load(Ordering::SeqCst) {
                "cancelled"
            } else {
                "error"
            });
            state["message"] = json!(if result.is_ok() {
                "四项数据库已更新，下次启动内核使用新数据"
            } else if !rollback_ok {
                "更新失败，部分文件回滚失败；已保留 geodata-updates 备份"
            } else {
                "更新未完成，原数据库已保留；请检查联网和目录权限"
            });
            state["file"] = json!("");
            state["busy"] = json!(false);
        }
        if rollback_ok
            && staging.parent() == Some(self.runtime.data.join("geodata-updates").as_path())
        {
            let _ = fs::remove_dir_all(staging);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn local_source() -> (String, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = tiny_http::Server::from_listener(listener, None).unwrap();
        let handle = std::thread::spawn(move || {
            for _ in 0..8 {
                let request = server
                    .recv_timeout(Duration::from_secs(10))
                    .unwrap()
                    .unwrap();
                let mut bytes = vec![1u8; 2048];
                bytes.extend_from_slice(b"\xab\xcd\xefMaxMind.com");
                let response = if request.url().ends_with(".sha256sum") {
                    format!("{} file", util::hash(&bytes)).into_bytes()
                } else {
                    bytes
                };
                request
                    .respond(tiny_http::Response::from_data(response))
                    .unwrap();
            }
        });
        (format!("http://{address}/"), handle)
    }
    #[test]
    fn verified_geodata_download_installs_all_files() {
        let temporary = tempfile::tempdir().unwrap();
        let runtime = Runtime::new(temporary.path(), &temporary.path().join("data")).unwrap();
        let updater = GeoUpdater::new(runtime.clone());
        let (source, server) = local_source();
        updater.run_sources(&[&source]);
        server.join().unwrap();
        assert_eq!(updater.status()["phase"], "done");
        for (name, _) in FILES {
            assert_eq!(
                fs::read(runtime.directory.join(name)).unwrap(),
                fs::read(temporary.path().join("bin/geodata").join(name)).unwrap()
            );
        }
        assert!(!updater.busy());
        runtime.cleanup();
    }
    #[test]
    fn partial_geodata_install_restores_old_files() {
        let temporary = tempfile::tempdir().unwrap();
        let bundled = temporary.path().join("bin/geodata");
        fs::create_dir_all(bundled.join("geoip.dat")).unwrap();
        fs::write(bundled.join("Country.mmdb"), b"old-bundled").unwrap();
        let runtime = Runtime::new(temporary.path(), &temporary.path().join("data")).unwrap();
        fs::write(runtime.directory.join("Country.mmdb"), b"old-runtime").unwrap();
        let updater = GeoUpdater::new(runtime.clone());
        let (source, server) = local_source();
        updater.run_sources(&[&source]);
        server.join().unwrap();
        assert_eq!(updater.status()["phase"], "error");
        assert_eq!(
            fs::read(bundled.join("Country.mmdb")).unwrap(),
            b"old-bundled"
        );
        assert_eq!(
            fs::read(runtime.directory.join("Country.mmdb")).unwrap(),
            b"old-runtime"
        );
        assert!(!updater.busy());
        runtime.cleanup();
    }
}
