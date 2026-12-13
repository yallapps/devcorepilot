//! Cross-platform process helpers (liveness, process-tree termination).

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

fn snapshot() -> System {
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    sys
}

pub fn is_alive(pid: u32) -> bool {
    let mut sys = System::new();
    let p = Pid::from_u32(pid);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[p]),
        true,
        ProcessRefreshKind::nothing(),
    );
    sys.process(p).is_some()
}

/// Guards against PID reuse: only treat a PID as ours if it still looks like an agent process.
pub fn looks_like_agent(pid: u32) -> bool {
    let mut sys = System::new();
    let p = Pid::from_u32(pid);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[p]),
        true,
        ProcessRefreshKind::nothing(),
    );
    sys.process(p)
        .map(|proc_| agent_like_name(&proc_.name().to_string_lossy()))
        .unwrap_or(false)
}

/// Executable names DevCorePilot starts as a session: every provider's agent (or the runtime
/// it runs on) and the plain terminals. Matched exactly (`sh` is not `ssh`, `bun` is not
/// `ubuntu`), or as `<name>-<platform>` for an agent's native build.
fn agent_like_name(name: &str) -> bool {
    let n = name.to_lowercase();
    let stem = n.strip_suffix(".exe").unwrap_or(&n);
    const AGENTS: &[&str] = &["claude", "codex", "opencode", "gemini", "node", "bun"];
    const SHELLS: &[&str] = &[
        "cmd",
        "powershell",
        "pwsh",
        "wsl",
        "bash",
        "zsh",
        "fish",
        "sh",
        "dash",
    ];
    AGENTS
        .iter()
        .any(|k| stem == *k || stem.strip_prefix(k).is_some_and(|r| r.starts_with('-')))
        || SHELLS.contains(&stem)
}

/// Whether `pid` is still the process started for a session at `started_at` (RFC 3339): alive,
/// named like an agent or a shell, and started at that time (a few seconds early for clock
/// rounding, up to two minutes late). A PID reused after a reboot, by the Claude desktop app or
/// by the user's own terminal, belongs to a process started later: it is never taken (or
/// terminated) as the session's. Without a recorded start, the name alone decides.
pub fn is_session_process(pid: u32, started_at: Option<&str>) -> bool {
    session_process(pid, started_at, true)
}

/// Like [`is_session_process`] without the name list: enough to refuse starting the session a
/// second time (an agent set in Settings › Agents can have any executable name), never used to
/// terminate anything.
pub fn may_still_run_session(pid: u32, started_at: Option<&str>) -> bool {
    session_process(pid, started_at, false)
}

fn session_process(pid: u32, started_at: Option<&str>, check_name: bool) -> bool {
    let mut sys = System::new();
    let p = Pid::from_u32(pid);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[p]),
        true,
        ProcessRefreshKind::nothing(),
    );
    let Some(proc_) = sys.process(p) else {
        return false;
    };
    if check_name && !agent_like_name(&proc_.name().to_string_lossy()) {
        return false;
    }
    let Some(at) = started_at
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp())
    else {
        // No start time to compare: only a known agent or shell name identifies it.
        return check_name;
    };
    started_near(proc_.start_time() as i64, at)
}

fn started_near(process_start: i64, session_start: i64) -> bool {
    (session_start - 5..=session_start + 120).contains(&process_start)
}

/// Kill `pid` and all its descendants (children first).
pub fn kill_tree(pid: u32) {
    let sys = snapshot();
    let root = Pid::from_u32(pid);
    let mut order = vec![root];
    let mut i = 0;
    while i < order.len() {
        let parent = order[i];
        for (cpid, p) in sys.processes() {
            if p.parent() == Some(parent) && !order.contains(cpid) {
                order.push(*cpid);
            }
        }
        i += 1;
    }
    for p in order.iter().rev() {
        if let Some(proc_) = sys.process(*p) {
            proc_.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_provider_and_shell_is_recognised() {
        for n in [
            "claude.exe",
            "codex",
            "opencode.exe",
            "gemini",
            "node.exe",
            "bun",
            "cmd.exe",
            "powershell.exe",
            "pwsh",
            "wsl.exe",
            "bash",
            "zsh",
            "fish",
            "sh",
        ] {
            assert!(agent_like_name(n), "{n}");
        }
        assert!(agent_like_name("codex-x86_64-pc-windows-msvc.exe"));
        for n in [
            "ubuntu.exe",
            "claudette.exe",
            "nodemon",
            "svchost.exe",
            "ssh.exe",
            "explorer.exe",
            "chrome",
            "shellhost.exe",
        ] {
            assert!(!agent_like_name(n), "{n}");
        }
    }

    #[test]
    fn a_session_process_is_the_one_started_with_the_session() {
        assert!(started_near(1_000, 1_000) && started_near(1_100, 1_000));
        assert!(started_near(997, 1_000), "clock rounding");
        assert!(!started_near(1_000 + 3_600, 1_000), "reused after a reboot");
        assert!(
            !started_near(900, 1_000),
            "running before the session started"
        );
        #[cfg(windows)]
        let mut child = std::process::Command::new("cmd")
            .args(["/c", "ping -n 30 127.0.0.1 >NUL"])
            .spawn()
            .unwrap();
        #[cfg(not(windows))]
        let mut child = std::process::Command::new("sh")
            .args(["-c", "sleep 30; true"])
            .spawn()
            .unwrap();
        let now = chrono::Utc::now();
        let at = |d: chrono::Duration| (now + d).to_rfc3339();
        assert!(is_session_process(
            child.id(),
            Some(&at(chrono::Duration::zero()))
        ));
        assert!(is_session_process(child.id(), None));
        // Any name blocks a second start, as long as the start time matches: a program with no
        // agent or shell name, started just now (not the test binary, started long before).
        #[cfg(windows)]
        let mut other = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        #[cfg(not(windows))]
        let mut other = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let started = (chrono::Utc::now()).to_rfc3339();
        assert!(!is_session_process(other.id(), None), "not an agent name");
        assert!(may_still_run_session(other.id(), Some(&started)));
        assert!(
            !may_still_run_session(other.id(), None),
            "without a start time, a reused PID never blocks"
        );
        let _ = other.kill();
        let _ = other.wait();
        assert!(!is_session_process(
            child.id(),
            Some(&at(chrono::Duration::hours(-2)))
        ));
        let _ = child.kill();
        let _ = child.wait();
        assert!(!is_session_process(child.id(), None));
    }

    #[test]
    fn current_process_is_alive() {
        assert!(is_alive(std::process::id()));
    }

    #[test]
    fn kill_tree_terminates_child() {
        #[cfg(windows)]
        let mut child = std::process::Command::new("cmd")
            .args(["/c", "ping -n 30 127.0.0.1 >NUL"])
            .spawn()
            .unwrap();
        #[cfg(not(windows))]
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        assert!(is_alive(pid));
        kill_tree(pid);
        let status = child.wait().unwrap();
        assert!(!status.success());
    }
}
