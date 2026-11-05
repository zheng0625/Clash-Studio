use crate::{runtime::Runtime, util};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
#[derive(Default)]
struct Group {
    bytes: u64,
    private: u64,
    working: u64,
    count: u64,
    missing: u64,
    private_missing: u64,
    working_missing: u64,
}
fn sample(pid: u32, fallback: u64) -> Option<(u64, Option<u64>, Option<u64>)> {
    #[cfg(windows)]
    {
        let _ = fallback;
        windows_sample(pid)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = fallback;
        linux_pss(&std::path::PathBuf::from(format!("/proc/{pid}")))
            .map(|bytes| (bytes, None, None))
    }
}

#[cfg(any(target_os = "linux", test))]
fn parse_pss(text: &str) -> Option<u64> {
    let mut total = None;
    for line in text.lines().filter(|line| line.starts_with("Pss:")) {
        let mut fields = line.split_whitespace();
        fields.next();
        let bytes = fields.next()?.parse::<u64>().ok()?.checked_mul(1024)?;
        if fields.next()? != "kB" || fields.next().is_some() {
            return None;
        }
        total = Some(total.unwrap_or(0u64).checked_add(bytes)?);
    }
    total
}

#[cfg(any(target_os = "linux", test))]
fn linux_pss(directory: &std::path::Path) -> Option<u64> {
    match std::fs::read_to_string(directory.join("smaps_rollup")) {
        Ok(text) => parse_pss(&text),
        // Older kernels may lack rollup; sum each mapping's Pss in smaps.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            parse_pss(&std::fs::read_to_string(directory.join("smaps")).ok()?)
        }
        // Permission errors or exited processes must not turn into RSS or zero.
        Err(_) => None,
    }
}
#[cfg(windows)]
fn windows_sample(pid: u32) -> Option<(u64, Option<u64>, Option<u64>)> {
    use windows_sys::Win32::{Foundation::*, System::Threading::*};
    #[repr(C)]
    struct Counters {
        cb: u32,
        faults: u32,
        peak: usize,
        working: usize,
        pool_peak: usize,
        pool: usize,
        nonpaged_peak: usize,
        nonpaged: usize,
        pagefile: usize,
        pagefile_peak: usize,
        private: usize,
        private_working: usize,
        shared: u64,
    }
    #[link(name = "psapi")]
    extern "system" {
        fn GetProcessMemoryInfo(handle: HANDLE, info: *mut Counters, size: u32) -> i32;
        fn QueryWorkingSet(handle: HANDLE, buffer: *mut std::ffi::c_void, size: u32) -> i32;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut counters: Counters = std::mem::zeroed();
        counters.cb = std::mem::size_of::<Counters>() as u32;
        counters.private_working = usize::MAX;
        if GetProcessMemoryInfo(
            handle,
            &mut counters,
            std::mem::size_of::<Counters>() as u32,
        ) == 0
        {
            counters.cb = std::mem::offset_of!(Counters, private_working) as u32;
            if GetProcessMemoryInfo(
                handle,
                &mut counters,
                std::mem::offset_of!(Counters, private_working) as u32,
            ) == 0
            {
                CloseHandle(handle);
                return None;
            }
        }
        CloseHandle(handle);
        let private_working = if counters.private_working != usize::MAX {
            Some(counters.private_working as u64)
        } else {
            let handle = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid);
            let mut result = None;
            if !handle.is_null() {
                let mut capacity = 16384;
                for _ in 0..3 {
                    if capacity > 32 * 1024 * 1024 / std::mem::size_of::<usize>() - 1 {
                        break;
                    }
                    let mut buffer = vec![0usize; capacity + 1];
                    if QueryWorkingSet(
                        handle,
                        buffer.as_mut_ptr().cast(),
                        (buffer.len() * std::mem::size_of::<usize>()) as u32,
                    ) != 0
                    {
                        if buffer[0] <= capacity {
                            result = Some(
                                buffer[1..=buffer[0]]
                                    .iter()
                                    .filter(|entry| **entry & (1 << 8) == 0)
                                    .count() as u64
                                    * 4096,
                            );
                        }
                        break;
                    }
                    if GetLastError() != ERROR_BAD_LENGTH {
                        break;
                    }
                    capacity = (capacity * 2).max(buffer[0] + 1024);
                }
                CloseHandle(handle);
            }
            result
        };
        Some((
            counters.working as u64,
            Some(counters.private as u64),
            private_working,
        ))
    }
}
pub fn memory(runtime: &Runtime, parent: u32) -> Value {
    let system = process_inventory();
    let own = std::process::id();
    let core = runtime.pid();
    let mut pids = HashSet::from([own]);
    if parent != 0 {
        if let Some(process) = system.process(sysinfo::Pid::from_u32(parent)) {
            let name = process.name().to_string_lossy().to_lowercase();
            if (name.starts_with("clashstudio") || name.starts_with("clash-studio"))
                && system
                    .process(sysinfo::Pid::from_u32(own))
                    .and_then(|p| p.parent())
                    .is_some_and(|p| p.as_u32() == parent)
            {
                pids.insert(parent);
            }
        }
    }
    if core != 0 {
        pids.insert(core);
    }
    loop {
        let previous = pids.len();
        for (pid, p) in system.processes() {
            if p.parent().is_some_and(|p| pids.contains(&p.as_u32())) {
                pids.insert(pid.as_u32());
            }
        }
        if previous == pids.len() {
            break;
        }
    }
    let mut groups: HashMap<&str, Group> =
        ["desktop", "webview", "service", "core", "probe", "other"]
            .iter()
            .map(|kind| (*kind, Group::default()))
            .collect();
    for pid in pids {
        if let Some(process) = system.process(sysinfo::Pid::from_u32(pid)) {
            let name = process.name().to_string_lossy().to_lowercase();
            let kind = if pid == own {
                "service"
            } else if pid == core && name.starts_with("mihomo") {
                "core"
            } else if name.starts_with("mihomo") {
                if process.parent().is_some_and(|p| p.as_u32() == core) {
                    "core"
                } else {
                    "probe"
                }
            } else if is_webview(&name) {
                "webview"
            } else if name.starts_with("clashstudio") || name.starts_with("clash-studio") {
                "desktop"
            } else {
                "other"
            };
            let group = groups.get_mut(kind).unwrap();
            group.count += 1;
            if let Some((bytes, private, working)) = sample(pid, process.memory()) {
                group.bytes += bytes;
                if let Some(private) = private {
                    group.private += private;
                } else {
                    group.private_missing += 1;
                }
                if let Some(working) = working {
                    group.working += working;
                } else {
                    group.working_missing += 1;
                }
            } else {
                group.missing += 1;
                group.private_missing += 1;
                group.working_missing += 1;
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        pss_response(&groups)
    }
    #[cfg(not(target_os = "linux"))]
    {
    let count = groups.values().map(|g| g.count).sum::<u64>();
    let missing = groups.values().map(|g| g.missing).sum::<u64>();
    let working_missing = groups.values().map(|g| g.working_missing).sum::<u64>();
    let private_missing = groups.values().map(|g| g.private_missing).sum::<u64>();
    let status = |missing| {
        if count == 0 || count == missing {
            "unavailable"
        } else if missing > 0 {
            "partial"
        } else {
            "ok"
        }
    };
    let processes=["desktop","webview","service","core","probe","other"].iter().map(|kind|{let g=&groups[kind];json!({"kind":kind,"bytes":if g.count>0&&g.missing==g.count{None}else{Some(g.bytes)},"private_bytes":if g.private_missing>0{None}else{Some(g.private)},"private_working_set_bytes":if g.count>0&&g.working_missing==g.count{None}else{Some(g.working)},"process_count":g.count,"unreadable_count":g.missing,"private_unreadable_count":g.private_missing,"private_working_set_unreadable_count":g.working_missing})}).collect::<Vec<_>>();
    json!({"status":status(missing),"total_bytes":if count>missing{Some(groups.values().map(|g|g.bytes).sum::<u64>())}else{None},"private_total_bytes":if count>0&&private_missing==0{Some(groups.values().map(|g|g.private).sum::<u64>())}else{None},"processes":processes,"unreadable_count":missing,"sampled_at":util::now(),"method":"working_set_sum","private_method":if cfg!(windows){"private_commit_sum"}else{"rss_anon_sum"},"private_scope":"application_process_tree","private_working_set_total_bytes":if count>working_missing{Some(groups.values().map(|g|g.working).sum::<u64>())}else{None},"private_working_set_status":status(working_missing),"private_working_set_unreadable_count":working_missing,"ram_method":if cfg!(windows){"private_working_set_sum"}else{"working_set_sum"},"scope":"application_process_tree"})
    }
}

#[cfg(any(target_os = "linux", test))]
fn pss_response(groups: &HashMap<&str, Group>) -> Value {
    let count = groups.values().map(|group| group.count).sum::<u64>();
    let missing = groups.values().map(|group| group.missing).sum::<u64>();
    let processes = ["desktop", "webview", "service", "core", "probe", "other"].iter().map(|kind| {
        let group = &groups[kind];
        json!({"kind":kind,"bytes":if group.count>0 && group.count==group.missing {None} else {Some(group.bytes)},
               "process_count":group.count,"unreadable_count":group.missing})
    }).collect::<Vec<_>>();
    json!({"status":if count==missing {"unavailable"} else if missing>0 {"partial"} else {"ok"},
           "total_bytes":if count>missing {Some(groups.values().map(|group|group.bytes).sum::<u64>())} else {None},
           "processes":processes,"unreadable_count":missing,"sampled_at":util::now(),
           "method":"pss_sum","ram_method":"pss_sum","scope":"application_process_tree"})
}

fn process_inventory() -> sysinfo::System {
    // Linux tasks share their process address space. Including them in the
    // process tree counts that address space once per thread.
    sysinfo::System::new_with_specifics(sysinfo::RefreshKind::nothing().with_processes(
        sysinfo::ProcessRefreshKind::nothing().with_memory().without_tasks(),
    ))
}

fn is_webview(name: &str) -> bool {
    // /proc comm truncates WebKitNetworkProcess and WebKitWebProcess names.
    name.contains("webview") || name.starts_with("webkit")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pss_parsing_sums_only_pss_and_rejects_invalid_data() {
        assert_eq!(parse_pss("Rss: 999 kB\nPss: 21 kB\nPss_Anon: 9 kB\nPss: 4 kB\n"), Some(25*1024));
        assert_eq!(parse_pss("Pss: 0 kB\n"), Some(0));
        for text in ["Rss: 99 kB", "Pss: bad kB", "Pss: 1 MB", "Pss: 18446744073709551615 kB"] {
            assert_eq!(parse_pss(text), None);
        }
    }

    #[test]
    fn pss_uses_rollup_or_legacy_smaps_without_rss_substitution() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("smaps"), "Pss: 2 kB\nPss: 3 kB\n").unwrap();
        assert_eq!(linux_pss(dir.path()), Some(5*1024));
        std::fs::write(dir.path().join("smaps_rollup"), "Pss: 7 kB\n").unwrap();
        assert_eq!(linux_pss(dir.path()), Some(7*1024));
        std::fs::write(dir.path().join("smaps_rollup"), "Rss: 999 kB\n").unwrap();
        assert_eq!(linux_pss(dir.path()), None);
        std::fs::remove_file(dir.path().join("smaps_rollup")).unwrap();
        std::fs::create_dir(dir.path().join("smaps_rollup")).unwrap();
        assert_eq!(linux_pss(dir.path()), None);
    }

    #[test]
    fn pss_response_preserves_missing_data_and_omits_other_metrics() {
        let mut groups = ["desktop","webview","service","core","probe","other"].iter()
            .map(|kind| (*kind, Group::default())).collect::<HashMap<_,_>>();
        assert_eq!(pss_response(&groups)["status"], "unavailable");
        assert!(pss_response(&groups)["total_bytes"].is_null());
        groups.get_mut("desktop").unwrap().count=1;
        groups.get_mut("desktop").unwrap().bytes=1024;
        groups.get_mut("webview").unwrap().count=1;
        groups.get_mut("webview").unwrap().missing=1;
        let partial = pss_response(&groups);
        assert_eq!(partial["status"], "partial");
        assert_eq!(partial["total_bytes"], 1024);
        assert!(partial["processes"][1]["bytes"].is_null());
        assert!(partial.get("private_total_bytes").is_none());
        assert!(partial["processes"][0].get("private_bytes").is_none());
        groups.get_mut("webview").unwrap().missing=0;
        assert_eq!(pss_response(&groups)["status"], "ok");
    }

    #[test]
    fn webview_names_include_linux_webkit_and_windows_webview() {
        for name in ["webkitnetworkpr", "webkitwebproces", "webkitgpuproces", "msedgewebview2.exe"] {
            assert!(is_webview(name), "{name}");
        }
        assert!(!is_webview("clashstudio"));
        assert!(!is_webview("mihomo"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn process_inventory_excludes_real_linux_threads() {
        use std::sync::{mpsc, Arc, Barrier};
        let barrier = Arc::new(Barrier::new(5));
        let (send, receive) = mpsc::channel();
        let threads = (0..4).map(|_| {
            let barrier = barrier.clone();
            let send = send.clone();
            std::thread::spawn(move || {
                send.send(unsafe { libc::syscall(libc::SYS_gettid) as u32 }).unwrap();
                barrier.wait();
            })
        }).collect::<Vec<_>>();
        let tids = (0..4).map(|_| receive.recv().unwrap()).collect::<Vec<_>>();
        let system = process_inventory();
        let excludes_threads = tids.iter().all(|tid| !system.processes().contains_key(&sysinfo::Pid::from_u32(*tid)));
        let own_present = system.process(sysinfo::Pid::from_u32(std::process::id())).is_some();
        barrier.wait();
        for thread in threads { thread.join().unwrap(); }
        assert!(own_present);
        assert!(excludes_threads, "User threads must not appear as separate memory consumers");
    }
}
