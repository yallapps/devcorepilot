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
        .map(|proc_| {
            let n = proc_.name().to_string_lossy().to_lowercase();
            ["claude", "codex", "node", "cmd", "bun"]
                .iter()
                .any(|k| n.contains(k))
        })
        .unwrap_or(false)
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
