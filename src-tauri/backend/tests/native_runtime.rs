//! Real-core regressions. No TUN, elevation, external traffic or system proxy.
use clash_studio_backend::{config, error::Error, runtime::Runtime, util};
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
const SOURCE:&str="proxies: [{name: A, type: socks5, server: 127.0.0.1, port: 9}]\nproxy-groups: [{name: Work, type: select, proxies: [A, REJECT]}]\nrules: ['MATCH,Work']\n";
fn setup() -> Option<(tempfile::TempDir, Arc<Runtime>, u16)> {
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    let name = if cfg!(windows) {
        "mihomo-windows-amd64-compatible.exe"
    } else {
        "mihomo-linux-amd64"
    };
    let binary = repository.join("bin").join(name);
    if !binary.exists() {
        eprintln!("real-core regression skipped: bundled core unavailable");
        return None;
    }
    let temporary = tempfile::tempdir().unwrap();
    fs::create_dir(temporary.path().join("bin")).unwrap();
    let target = temporary.path().join("bin").join(name);
    fs::hard_link(&binary, &target)
        .or_else(|_| fs::copy(&binary, &target).map(|_| ()))
        .unwrap();
    fs::create_dir_all(temporary.path().join("data")).unwrap();
    let runtime = Runtime::with_launcher(
        &temporary.path().canonicalize().unwrap(),
        &temporary.path().join("data").canonicalize().unwrap(),
        PathBuf::from(env!("CARGO_BIN_EXE_clash-studio-service")).as_path(),
    )
    .unwrap();
    let port = util::free_mixed_port().unwrap();
    Some((temporary, runtime, port))
}

#[test]
fn canonical_data_path_loads_geoip_database_on_validate_start_and_reload() {
    let Some((_temp, runtime, port)) = setup() else {
        return;
    };
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    let database = repository.join("bin/geodata/Country.mmdb");
    if !database.is_file() {
        eprintln!("GeoIP regression skipped: bundled database unavailable");
        return;
    }
    fs::copy(&database, runtime.directory.join("Country.mmdb")).unwrap();
    let source = SOURCE.replace(
        "rules: ['MATCH,Work']",
        "rules: ['GEOIP,CN,DIRECT', 'MATCH,Work']",
    );
    let apply = |revision| {
        runtime
            .apply(
                composed(&source),
                row(revision),
                port,
                false,
                "mixed",
                Some("manual"),
                runtime.cancel.load(Ordering::SeqCst),
                "geoip",
                || Ok(()),
            )
            .unwrap()
    };
    assert_eq!(apply(1)["running"], true);
    assert_eq!(apply(2)["active"]["revision"], 2);
    assert_eq!(
        util::hash(fs::read(&database).unwrap()),
        util::hash(fs::read(runtime.directory.join("Country.mmdb")).unwrap())
    );
    runtime.cleanup();
}
fn composed(source: &str) -> Value {
    json!({"config":config::parse_config(source).unwrap(),"errors":[],"workspace_revision":1})
}
fn row(revision: u64) -> Value {
    json!({"id":"test","title":"Synthetic","enabled":true,"revision":revision})
}
fn start(runtime: &Runtime, port: u16) {
    runtime
        .apply(
            composed(SOURCE),
            row(1),
            port,
            false,
            "mixed",
            Some("manual"),
            runtime.cancel.load(Ordering::SeqCst),
            "initial",
            || Ok(()),
        )
        .unwrap();
}

#[test]
fn hot_reload_failure_restores_previous_config_and_selector() {
    let Some((_temp, runtime, port)) = setup() else {
        return;
    };
    start(&runtime, port);
    let old = runtime.active();
    runtime
        .request(
            "PUT",
            "/proxies/Work",
            Some(&json!({"name":"REJECT"})),
            Duration::from_secs(2),
        )
        .unwrap();
    let calls = AtomicUsize::new(0);
    let changed = SOURCE.replace("MATCH,Work", "MATCH,REJECT");
    let error = runtime
        .apply(
            composed(&changed),
            row(2),
            port,
            false,
            "mixed",
            Some("manual"),
            runtime.cancel.load(Ordering::SeqCst),
            "rollback",
            || {
                if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    Ok(())
                } else {
                    Err(Error::conflict())
                }
            },
        )
        .unwrap_err();
    assert_eq!(error.detail["rollback"]["restored"], true);
    assert_eq!(runtime.active(), old);
    assert_eq!(
        runtime
            .request("GET", "/proxies", None, Duration::from_secs(2))
            .unwrap()["proxies"]["Work"]["now"],
        "REJECT"
    );
    let active =
        config::parse_config(&fs::read_to_string(runtime.directory.join("active.yaml")).unwrap())
            .unwrap();
    assert_eq!(active["rules"], json!(["MATCH,Work"]));
    runtime.cleanup();
    assert!(!runtime.alive());
}

#[test]
fn stop_cancels_an_inflight_apply_and_status_does_not_wait_for_it() {
    let Some((_temp, runtime, port)) = setup() else {
        return;
    };
    start(&runtime, port);
    let (entered, wait) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let worker = runtime.clone();
    let apply = std::thread::spawn(move || {
        worker.apply(
            composed(SOURCE),
            row(2),
            port,
            false,
            "mixed",
            Some("manual"),
            worker.cancel.load(Ordering::SeqCst),
            "cancelled",
            || {
                let _ = entered.send(());
                gate.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(())
            },
        )
    });
    wait.recv_timeout(Duration::from_secs(5)).unwrap();
    let began = Instant::now();
    assert_eq!(runtime.status()["running"], true);
    assert!(began.elapsed() < Duration::from_millis(250));
    let stop_runtime = runtime.clone();
    let stopper = std::thread::spawn(move || stop_runtime.stop("stop"));
    while runtime.cancel.load(Ordering::SeqCst) == 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    release.send(()).unwrap();
    assert!(apply.join().unwrap().is_err());
    assert_eq!(stopper.join().unwrap()["running"], false);
    assert!(runtime.active().is_null());
    assert_eq!(runtime.connections().unwrap()["connections"], json!([]));
    let (config, row) = runtime.current_inputs();
    assert!(config.is_null() && row.is_null());
}

#[test]
fn abnormal_core_exit_releases_caches_and_active_identity() {
    let Some((_temp, runtime, port)) = setup() else {
        return;
    };
    start(&runtime, port);
    runtime.connections().unwrap();
    let pid = runtime.pid();
    #[cfg(windows)]
    {
        use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*};
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
            assert!(!handle.is_null());
            TerminateProcess(handle, 1);
            CloseHandle(handle);
        }
    }
    #[cfg(unix)]
    unsafe {
        libc::kill(pid as i32, libc::SIGTERM);
    }
    let deadline = Instant::now() + Duration::from_secs(8);
    while runtime.alive() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(25));
    }
    runtime.monitor();
    assert!(!runtime.alive());
    assert!(runtime.active().is_null());
    let (config, row) = runtime.current_inputs();
    assert!(config.is_null() && row.is_null());
    assert_eq!(runtime.connections().unwrap()["connections"], json!([]));
    assert_eq!(runtime.traffic().unwrap()["running"], false);
    assert!(!runtime.proxy.has_backup());
    runtime.cleanup();
}

#[test]
fn settings_reject_invalid_dns_and_lan_auth() {
    use clash_studio_backend::settings::Settings;
    for settings in [
        json!({"mixed_port":80}),
        json!({"lan_auth":true,"lan_password":"short"}),
        json!({"dns_override":{"enabled":true,"nameserver":[]}}),
        json!({"dns_override":{"bootstrap":["https://example.invalid"]}}),
        json!({"dns_override":{"nameserver":["https://user:secret@example.invalid/dns"]}}),
    ] {
        assert!(Settings::parse(settings).is_err());
    }
    let settings =
        Settings::parse(json!({"allow_lan":true,"lan_password":"legacy-password"})).unwrap();
    assert!(settings.lan_auth);
    assert!(util::hash("synthetic").len() == 64);
}
