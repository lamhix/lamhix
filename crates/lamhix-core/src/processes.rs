//! `kill chrome` ends a running program; `port 3000` shows what listens on a port and
//! ends it. The list is taken once each time one of these modes is entered.

use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

pub const KILL_PREFIX: &str = "kill ";
pub const PORT_PREFIX: &str = "port ";

#[derive(Debug, Clone, PartialEq)]
pub struct Process {
    pub pid: u32,
    /// The program's file name, e.g. `chrome.exe` or `node`.
    pub name: String,
    /// Resident memory in bytes, 0 when unknown.
    pub memory: u64,
}

/// The name of one that isn't in the list, such as another user's.
const UNKNOWN: &str = "unknown program";

/// A TCP port something is listening on.
#[derive(Debug, Clone, PartialEq)]
pub struct Listener {
    pub port: u16,
    pub pid: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub processes: Vec<Process>,
    pub listeners: Vec<Listener>,
}

impl Snapshot {
    fn name_of(&self, pid: u32) -> &str {
        self.processes
            .iter()
            .find(|p| p.pid == pid)
            .map_or(UNKNOWN, |p| p.name.as_str())
    }
}

/// Whether `query` asks for processes or ports, so the app takes a [`snapshot`].
pub fn is_mode(query: &str) -> bool {
    let query = query.trim_start();
    query.starts_with(KILL_PREFIX) || query.starts_with(PORT_PREFIX)
}

/// The running programs and listening ports, without Lamhix itself.
pub fn snapshot() -> Snapshot {
    let own = std::process::id();
    let mut snapshot = platform::snapshot();
    snapshot.processes.retain(|p| p.pid != own);
    snapshot.listeners.sort_by_key(|l| (l.port, l.pid));
    snapshot.listeners.dedup();
    snapshot
}

/// This process's resident memory in bytes (the working set on Windows), which counts
/// shared libraries such as the graphics driver too.
pub fn own_memory() -> Option<u64> {
    platform::own_memory()
}

/// Memory only this process uses, in bytes: private bytes on Windows (near Task
/// Manager's figure), anonymous resident memory on Linux. `None` on macOS.
pub fn own_private_memory() -> Option<u64> {
    platform::own_private_memory()
}

/// Rows for a `kill …` or `port …` query; `None` for other queries.
pub fn search(
    searcher: &mut Searcher,
    query: &str,
    snapshot: Option<&Snapshot>,
) -> Option<Vec<Item>> {
    let query = query.trim_start();
    if let Some(rest) = query.strip_prefix(KILL_PREFIX) {
        return Some(kill_rows(searcher, rest.trim(), snapshot?));
    }
    let rest = query.strip_prefix(PORT_PREFIX)?;
    Some(port_rows(rest.trim(), snapshot?))
}

/// One program, all its processes: "chrome.exe" with 30 processes is ended as one.
struct Group<'a> {
    name: &'a str,
    pids: Vec<u32>,
    memory: u64,
}

fn groups(snapshot: &Snapshot) -> Vec<Group<'_>> {
    let mut groups: Vec<Group> = Vec::new();
    for p in &snapshot.processes {
        match groups
            .iter_mut()
            .find(|g| g.name.eq_ignore_ascii_case(&p.name))
        {
            Some(group) => {
                group.pids.push(p.pid);
                group.memory += p.memory;
            }
            None => groups.push(Group {
                name: &p.name,
                pids: vec![p.pid],
                memory: p.memory,
            }),
        }
    }
    groups
}

fn kill_rows(searcher: &mut Searcher, rest: &str, snapshot: &Snapshot) -> Vec<Item> {
    let groups = groups(snapshot);
    let mut order: Vec<(usize, u32)> = if rest.is_empty() {
        (0..groups.len()).map(|i| (i, 0)).collect()
    } else {
        searcher.score_batch(rest, groups.iter().enumerate().map(|(i, g)| (i, g.name)))
    };
    // Best match first, then the biggest.
    order.sort_by(|(a, sa), (b, sb)| sb.cmp(sa).then(groups[*b].memory.cmp(&groups[*a].memory)));
    order
        .into_iter()
        .take(50)
        .map(|(i, _)| {
            let group = &groups[i];
            let count = match group.pids.len() {
                1 => format!("PID {}", group.pids[0]),
                n => format!("{n} processes"),
            };
            let subtitle = match group.memory {
                0 => count,
                bytes => format!("{count}, {}", size(bytes)),
            };
            kill_item(
                format!("proc:{}", group.name.to_lowercase()),
                group.name.to_string(),
                subtitle,
                group.pids.clone(),
                group.name,
            )
        })
        .collect()
}

fn port_rows(rest: &str, snapshot: &Snapshot) -> Vec<Item> {
    let rows: Vec<Item> = snapshot
        .listeners
        .iter()
        .filter(|l| rest.is_empty() || l.port.to_string().starts_with(rest))
        .map(|l| {
            let name = snapshot.name_of(l.pid);
            kill_item(
                format!("port:{}", l.port),
                format!("{name} on port {}", l.port),
                format!("PID {}, Enter twice to end it", l.pid),
                vec![l.pid],
                name,
            )
        })
        .collect();
    if rows.is_empty() {
        let what = if rest.is_empty() {
            "Nothing is listening on a TCP port".to_string()
        } else {
            format!("Nothing is listening on port {rest}")
        };
        return vec![
            Item::new(
                "port:none",
                what,
                Action::SetQuery(format!("{PORT_PREFIX}{rest}")),
            )
            .kind("Port")
            .glyph(Glyph::Text("⊘".into())),
        ];
    }
    rows
}

fn kill_item(id: String, title: String, subtitle: String, pids: Vec<u32>, name: &str) -> Item {
    let mut item = Item::new(id, title, Action::Kill(pids, name.into()))
        .subtitle(subtitle)
        .kind("Process")
        .glyph(Glyph::Text("✕".into()));
    item.confirm = true;
    item
}

fn size(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{mb:.0} MB")
    }
}

/// Those of `pids` that are still the program `name`. The list may have been on screen for a
/// while, and the system gives the numbers of programs that ended to new ones.
fn still(pids: &[u32], name: &str, now: &[Process]) -> Vec<u32> {
    let is_it = |pid: &u32| match now.iter().find(|p| p.pid == *pid) {
        Some(process) => process.name == name,
        None => name == UNKNOWN,
    };
    pids.iter().copied().filter(is_it).collect()
}

/// End the processes of the program `name` that were in a [`snapshot`]. Ones that are
/// already gone are not an error.
pub fn kill_listed(pids: &[u32], name: &str) -> anyhow::Result<()> {
    kill(&still(pids, name, &platform::processes()))
}

/// End the processes.
pub fn kill(pids: &[u32]) -> anyhow::Result<()> {
    let mut failed = Vec::new();
    for &pid in pids {
        if let Err(err) = platform::kill(pid) {
            log::warn!("could not end {pid}: {err:#}");
            failed.push(pid);
        }
    }
    anyhow::ensure!(
        failed.len() < pids.len() || pids.is_empty(),
        "could not end {} (it may need administrator rights)",
        failed
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    Ok(())
}

#[cfg(target_os = "windows")]
mod platform {
    use anyhow::Context as _;
    use windows::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
    use windows::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        TCP_TABLE_OWNER_PID_LISTENER,
    };
    use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess,
    };

    use super::{Listener, Process, Snapshot};

    pub fn snapshot() -> Snapshot {
        Snapshot {
            processes: processes(),
            listeners: listeners(),
        }
    }

    pub fn processes() -> Vec<Process> {
        let mut out = Vec::new();
        let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
            return out;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = unsafe { Process32FirstW(snap, &mut entry) };
        while next.is_ok() {
            let pid = entry.th32ProcessID;
            // 0 and 4 are the idle process and the kernel.
            if pid > 4 {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(260);
                out.push(Process {
                    pid,
                    name: String::from_utf16_lossy(&entry.szExeFile[..len]),
                    memory: memory(pid),
                });
            }
            next = unsafe { Process32NextW(snap, &mut entry) };
        }
        unsafe { CloseHandle(snap) }.ok();
        out
    }

    pub fn own_memory() -> Option<u64> {
        Some(memory(std::process::id())).filter(|&m| m > 0)
    }

    pub fn own_private_memory() -> Option<u64> {
        use windows::Win32::System::ProcessStatus::PROCESS_MEMORY_COUNTERS_EX;
        use windows::Win32::System::Threading::GetCurrentProcess;
        let mut counters = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let ok = unsafe {
            K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&raw mut counters).cast(),
                size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            )
        };
        ok.as_bool().then_some(counters.PrivateUsage as u64)
    }

    fn memory(pid: u32) -> u64 {
        let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            return 0;
        };
        let mut counters = PROCESS_MEMORY_COUNTERS::default();
        let ok = unsafe {
            K32GetProcessMemoryInfo(
                handle,
                &mut counters,
                size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            )
        };
        unsafe { CloseHandle(handle) }.ok();
        if ok.as_bool() {
            counters.WorkingSetSize as u64
        } else {
            0
        }
    }

    /// The raw table for one address family, grown until it fits.
    fn table(family: u32) -> Vec<u32> {
        let mut size = 0u32;
        let mut buf: Vec<u32> = Vec::new();
        for _ in 0..4 {
            let result = unsafe {
                GetExtendedTcpTable(
                    (!buf.is_empty()).then_some(buf.as_mut_ptr().cast()),
                    &mut size,
                    false,
                    family,
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            if result == NO_ERROR.0 && !buf.is_empty() {
                return buf;
            }
            if result != ERROR_INSUFFICIENT_BUFFER.0 && result != NO_ERROR.0 {
                return Vec::new();
            }
            buf = vec![0u32; (size as usize).div_ceil(4) + 64];
            size = (buf.len() * 4) as u32;
        }
        Vec::new()
    }

    fn rows<T: Copy>(buf: &[u32]) -> Vec<T> {
        let Some(&count) = buf.first() else {
            return Vec::new();
        };
        let count = count as usize;
        // Rows follow the count, aligned to 4 bytes.
        let start = unsafe { buf.as_ptr().add(1).cast::<T>() };
        let room = (buf.len() - 1) * 4 / size_of::<T>();
        (0..count.min(room))
            .map(|i| unsafe { *start.add(i) })
            .collect()
    }

    fn port(raw: u32) -> u16 {
        u16::from_be(raw as u16)
    }

    fn listeners() -> Vec<Listener> {
        let v4 = rows::<MIB_TCPROW_OWNER_PID>(&table(AF_INET.0 as u32))
            .into_iter()
            .map(|r| Listener {
                port: port(r.dwLocalPort),
                pid: r.dwOwningPid,
            });
        let v6 = rows::<MIB_TCP6ROW_OWNER_PID>(&table(AF_INET6.0 as u32))
            .into_iter()
            .map(|r| Listener {
                port: port(r.dwLocalPort),
                pid: r.dwOwningPid,
            });
        v4.chain(v6).filter(|l| l.pid > 4).collect()
    }

    pub fn kill(pid: u32) -> anyhow::Result<()> {
        let handle =
            unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }.context("opening the process")?;
        let result = unsafe { TerminateProcess(handle, 1) };
        unsafe { CloseHandle(handle) }.ok();
        result.context("ending the process")
    }
}

#[cfg(unix)]
mod platform {
    use std::process::Command;

    use anyhow::Context as _;

    use super::{Listener, Process, Snapshot};

    pub fn snapshot() -> Snapshot {
        Snapshot {
            processes: processes(),
            listeners: listeners(),
        }
    }

    fn output(program: &str, args: &[&str]) -> Option<String> {
        let out = Command::new(program).args(args).output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// A `/proc/self/status` field in bytes (Linux).
    fn status_field(name: &str) -> Option<u64> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let kb = status
            .lines()
            .find_map(|l| l.strip_prefix(name))?
            .trim()
            .trim_end_matches("kB")
            .trim()
            .parse::<u64>()
            .ok()?;
        Some(kb * 1024)
    }

    pub fn own_private_memory() -> Option<u64> {
        status_field("RssAnon:")
    }

    pub fn own_memory() -> Option<u64> {
        // Linux: VmRSS in /proc; macOS has no /proc, so ask ps.
        if let Some(bytes) = status_field("VmRSS:") {
            return Some(bytes);
        }
        let pid = std::process::id().to_string();
        let kb: u64 = output("ps", &["-o", "rss=", "-p", &pid])?
            .trim()
            .parse()
            .ok()?;
        Some(kb * 1024)
    }

    pub fn processes() -> Vec<Process> {
        // `comm` is the full path on macOS, the short name on Linux.
        let text = output("ps", &["-A", "-o", "pid=,rss=,comm="]).unwrap_or_default();
        super::parse_ps(&text)
    }

    fn listeners() -> Vec<Listener> {
        if let Some(text) = output("lsof", &["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpn"]) {
            return super::parse_lsof(&text);
        }
        output("ss", &["-ltnpH"])
            .map(|t| super::parse_ss(&t))
            .unwrap_or_default()
    }

    pub fn kill(pid: u32) -> anyhow::Result<()> {
        let status = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status()
            .context("running kill")?;
        anyhow::ensure!(status.success(), "kill refused");
        Ok(())
    }
}

/// `ps -A -o pid=,rss=,comm=` lines: pid, resident KB, program.
#[cfg_attr(windows, allow(dead_code))]
fn parse_ps(text: &str) -> Vec<Process> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let pid = parts.next()?.parse().ok()?;
            let kb: u64 = parts.next()?.parse().ok()?;
            let command = parts.collect::<Vec<_>>().join(" ");
            let name = command.rsplit('/').next()?.to_string();
            (!name.is_empty()).then_some(Process {
                pid,
                name,
                memory: kb * 1024,
            })
        })
        .collect()
}

/// `lsof -Fpn` output: `p<pid>` starts a process, `n<addr>:<port>` lines follow.
#[cfg_attr(windows, allow(dead_code))]
fn parse_lsof(text: &str) -> Vec<Listener> {
    let mut pid = None;
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(p) = line.strip_prefix('p') {
            pid = p.parse().ok();
        } else if let Some(addr) = line.strip_prefix('n')
            && let Some(pid) = pid
            && let Some(port) = addr.rsplit(':').next().and_then(|p| p.parse().ok())
        {
            out.push(Listener { port, pid });
        }
    }
    out
}

/// `ss -ltnpH` lines: `LISTEN 0 4096 0.0.0.0:3000 0.0.0.0:* users:(("node",pid=12,fd=20))`.
#[cfg_attr(windows, allow(dead_code))]
fn parse_ss(text: &str) -> Vec<Listener> {
    text.lines()
        .filter_map(|line| {
            let local = line.split_whitespace().nth(3)?;
            let port = local.rsplit(':').next()?.parse().ok()?;
            let pid = line
                .split("pid=")
                .nth(1)?
                .split([',', ')'])
                .next()?
                .parse()
                .ok()?;
            Some(Listener { port, pid })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Snapshot {
        Snapshot {
            processes: vec![
                Process {
                    pid: 10,
                    name: "chrome.exe".into(),
                    memory: 300 << 20,
                },
                Process {
                    pid: 11,
                    name: "chrome.exe".into(),
                    memory: 200 << 20,
                },
                Process {
                    pid: 20,
                    name: "node.exe".into(),
                    memory: 50 << 20,
                },
                Process {
                    pid: 30,
                    name: "Code.exe".into(),
                    memory: 0,
                },
            ],
            listeners: vec![
                Listener {
                    port: 3000,
                    pid: 20,
                },
                Listener {
                    port: 5432,
                    pid: 99,
                },
            ],
        }
    }

    fn titles(query: &str) -> Vec<String> {
        search(&mut Searcher::default(), query, Some(&snapshot()))
            .unwrap()
            .into_iter()
            .map(|i| i.title)
            .collect()
    }

    #[test]
    fn groups_a_program_and_ends_all_of_it() {
        let rows = search(&mut Searcher::default(), "kill chro", Some(&snapshot())).unwrap();
        assert_eq!(rows[0].title, "chrome.exe");
        assert_eq!(rows[0].subtitle.as_deref(), Some("2 processes, 500 MB"));
        assert_eq!(
            rows[0].action,
            Action::Kill(vec![10, 11], "chrome.exe".into())
        );
        assert!(rows[0].confirm);
        // Browsing lists the biggest first.
        assert_eq!(titles("kill ")[0], "chrome.exe");
    }

    #[test]
    fn a_number_that_is_another_program_now_is_left_alone() {
        let now = snapshot().processes;
        // 11 is Chrome's, 20 went to Node, and 77 is gone.
        assert_eq!(still(&[11, 20, 77], "chrome.exe", &now), [11]);
        assert_eq!(still(&[20, 99], UNKNOWN, &now), [99]);
    }

    #[test]
    fn finds_what_listens_on_a_port() {
        assert_eq!(titles("port 3000"), vec!["node.exe on port 3000"]);
        assert_eq!(titles("port 5432"), vec!["unknown program on port 5432"]);
        assert_eq!(
            titles("port 8080"),
            vec!["Nothing is listening on port 8080"]
        );
        assert_eq!(titles("port ").len(), 2);
    }

    #[test]
    fn other_queries_are_not_ours() {
        assert!(search(&mut Searcher::default(), "chrome", Some(&snapshot())).is_none());
        assert!(!is_mode("killer"));
        assert!(is_mode("kill node"));
    }

    #[test]
    fn parses_unix_tools() {
        let ps = parse_ps("  101  2048 /Applications/Zed.app/Contents/MacOS/zed\n 7 10 node\n");
        assert_eq!(ps[0].name, "zed");
        assert_eq!(ps[0].memory, 2048 * 1024);
        assert_eq!(ps[1].pid, 7);
        assert_eq!(
            parse_lsof("p42\nn*:3000\nn[::1]:3000\np7\nn127.0.0.1:5173\n"),
            vec![
                Listener {
                    port: 3000,
                    pid: 42
                },
                Listener {
                    port: 3000,
                    pid: 42
                },
                Listener { port: 5173, pid: 7 }
            ]
        );
        assert_eq!(
            parse_ss("LISTEN 0 4096 0.0.0.0:3000 0.0.0.0:* users:((\"node\",pid=12,fd=20))\n"),
            vec![Listener {
                port: 3000,
                pid: 12
            }]
        );
    }

    #[test]
    fn lists_this_machine() {
        let snap = super::snapshot();
        assert!(!snap.processes.is_empty());
        assert!(snap.processes.iter().all(|p| p.pid != std::process::id()));
    }
}
