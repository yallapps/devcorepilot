//! Agent sessions running anywhere on this computer, whatever started them (TD-033).
//!
//! `claude agents --json` (documented) lists Claude Code's interactive sessions. Codex, Gemini CLI
//! and OpenCode have no such command, so their running sessions are read from the operating
//! system's process list: program, arguments, working folder, start time and parent processes —
//! facts the OS reports, never terminal output. Their status is therefore unknown and shown as such.
//! The program that started a session (Claude Sessions Manager, Windows Terminal, PowerShell, VS
//! Code…) is the first ancestor that is not a shell, a terminal host or a runtime.

use crate::providers::ProviderId;
use std::collections::HashMap;
use std::path::PathBuf;

/// One process as the OS reports it (the parts used here).
#[derive(Debug, Clone, Default)]
pub struct Proc {
    pub pid: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub exe: Option<PathBuf>,
    pub cmd: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Unix seconds.
    pub start: u64,
}

/// An interactive agent session found in the process list.
#[derive(Debug, Clone, PartialEq)]
pub struct RunningAgent {
    pub provider: ProviderId,
    pub pid: u32,
    pub cwd: Option<String>,
    pub start: u64,
    pub launcher: Option<String>,
    /// From a documented resume option on the command line (`--resume <id>`, `resume <id>`, `--session <id>`).
    pub session_id: Option<String>,
    /// Ancestor PIDs, nearest first (used to recognise DevCorePilot's own sessions).
    pub ancestors: Vec<u32>,
    /// Ancestor programs, nearest first (DevCorePilot itself or its session host).
    pub ancestor_exes: Vec<PathBuf>,
}

fn stem(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    n.strip_suffix(".exe").unwrap_or(&n).to_string()
}

const RUNTIMES: &[&str] = &["node", "bun", "deno"];

/// Which agent a process is, from its program name or, for a script runtime, the package it runs.
/// Returns the arguments that follow the program or script.
fn identify(p: &Proc) -> Option<(ProviderId, Vec<String>)> {
    let name = stem(&p.name);
    let args = |skip: usize| p.cmd.iter().skip(skip).cloned().collect::<Vec<_>>();
    let native = match name.as_str() {
        "claude" => Some(ProviderId::ClaudeCode),
        "codex" => Some(ProviderId::Codex),
        "gemini" => Some(ProviderId::Gemini),
        "opencode" => Some(ProviderId::OpenCode),
        _ => None,
    };
    if let Some(id) = native {
        return Some((id, args(1)));
    }
    if !RUNTIMES.contains(&name.as_str()) {
        return None;
    }
    // node [runtime flags] <script> args…: the script path names the package.
    let script = p.cmd.iter().skip(1).position(|a| !a.starts_with('-'))? + 1;
    let s = p.cmd[script].replace('\\', "/").to_ascii_lowercase();
    let id = if s.contains("@anthropic-ai/claude-code") {
        ProviderId::ClaudeCode
    } else if s.contains("@openai/codex") {
        ProviderId::Codex
    } else if s.contains("@google/gemini-cli") {
        ProviderId::Gemini
    } else if s.contains("opencode-ai") || s.ends_with("/opencode") || s.ends_with("/opencode.js") {
        ProviderId::OpenCode
    } else {
        return None;
    };
    Some((id, args(script + 1)))
}

/// Non-interactive invocations (one-shot prompts, servers, maintenance commands) are not sessions.
fn interactive(provider: ProviderId, args: &[String]) -> bool {
    // Version and help queries (DevCorePilot's own agent detection runs `--version`) are not sessions.
    if args
        .iter()
        .any(|a| ["--version", "-v", "-V", "--help", "-h"].contains(&a.as_str()))
        || args
            .iter()
            .find(|a| !a.starts_with('-'))
            .is_some_and(|a| a == "version" || a == "help")
    {
        return false;
    }
    let first = args
        .iter()
        .find(|a| !a.starts_with('-'))
        .map(|s| s.to_ascii_lowercase());
    let has = |f: &[&str]| {
        args.iter()
            .any(|a| f.iter().any(|x| a == x || a.starts_with(&format!("{x}="))))
    };
    let sub = |list: &[&str]| first.as_deref().is_some_and(|f| list.contains(&f));
    match provider {
        ProviderId::ClaudeCode => {
            !has(&["-p", "--print"])
                && !sub(&[
                    "agents",
                    "mcp",
                    "update",
                    "upgrade",
                    "doctor",
                    "install",
                    "config",
                    "setup-token",
                    "migrate-installer",
                    "plugin",
                ])
        }
        ProviderId::Codex => !sub(&[
            "exec",
            "e",
            "mcp",
            "mcp-server",
            "login",
            "logout",
            "apply",
            "a",
            "app-server",
            "completion",
            "debug",
            "sandbox",
            "proto",
            "cloud",
            "features",
        ]),
        ProviderId::Gemini => !has(&["-p", "--prompt"]) && !sub(&["mcp", "extensions"]),
        ProviderId::OpenCode => !sub(&[
            "run",
            "serve",
            "web",
            "mcp",
            "auth",
            "models",
            "stats",
            "export",
            "import",
            "github",
            "upgrade",
            "debug",
            "acp",
            "agent",
            "uninstall",
        ]),
        ProviderId::Shell => false,
    }
}

fn is_session_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The session id given on the command line through the agent's documented resume option.
fn session_id(provider: ProviderId, args: &[String]) -> Option<String> {
    let after = |flags: &[&str]| {
        args.iter().enumerate().find_map(|(i, a)| {
            flags.iter().find_map(|f| {
                if a == f {
                    args.get(i + 1).cloned()
                } else {
                    a.strip_prefix(&format!("{f}=")).map(String::from)
                }
            })
        })
    };
    let id = match provider {
        ProviderId::ClaudeCode => after(&["--resume", "-r", "--session-id"]),
        ProviderId::Gemini => after(&["--resume", "-r"]),
        ProviderId::OpenCode => after(&["--session", "-s"]),
        ProviderId::Codex => {
            let first = args.iter().position(|a| !a.starts_with('-'));
            first.filter(|&i| args[i] == "resume").and_then(|i| {
                args.iter()
                    .skip(i + 1)
                    .find(|a| !a.starts_with('-'))
                    .cloned()
            })
        }
        ProviderId::Shell => None,
    };
    id.filter(|s| is_session_id(s))
}

/// Shells, terminal hosts and runtimes are skipped to name the program that started a session.
const PLUMBING: &[&str] = &[
    "cmd",
    "powershell",
    "pwsh",
    "bash",
    "sh",
    "zsh",
    "fish",
    "dash",
    "nu",
    "conhost",
    "openconsole",
    "node",
    "bun",
    "deno",
    "wsl",
    "wslhost",
    "login",
    "sudo",
    "su",
    "env",
    "script",
    "npm",
    "npx",
    "pnpm",
    "yarn",
    "claude",
    "codex",
    "gemini",
    "opencode",
    "winpty-agent",
];
/// Ancestors that mean "started directly by the user" (desktop, session manager): the nearest shell is then the launcher.
const ROOTS: &[&str] = &[
    "explorer", "systemd", "launchd", "init", "sihost", "svchost", "services", "wininit",
];

fn pretty(name: &str) -> String {
    match stem(name).as_str() {
        "windowsterminal" => "Windows Terminal".into(),
        "code" => "VS Code".into(),
        "cmd" => "Command Prompt".into(),
        "powershell" => "Windows PowerShell".into(),
        "pwsh" => "PowerShell".into(),
        "wezterm-gui" => "WezTerm".into(),
        "gnome-terminal-server" => "GNOME Terminal".into(),
        "konsole" => "Konsole".into(),
        "iterm2" => "iTerm2".into(),
        n if n.starts_with("devcorepilot") => "DevCorePilot".into(),
        _ => {
            let n = name
                .strip_suffix(".exe")
                .or_else(|| name.strip_suffix(".EXE"))
                .unwrap_or(name);
            n.to_string()
        }
    }
}

/// Name of the program that started a session, from its ancestors (nearest first).
pub fn launcher(ancestors: &[&Proc]) -> Option<String> {
    let mut nearest_shell = None;
    for p in ancestors {
        let s = stem(&p.name);
        if ROOTS.contains(&s.as_str()) {
            break;
        }
        if PLUMBING.contains(&s.as_str()) {
            if nearest_shell.is_none()
                && [
                    "cmd",
                    "powershell",
                    "pwsh",
                    "bash",
                    "zsh",
                    "fish",
                    "sh",
                    "nu",
                    "wsl",
                ]
                .contains(&s.as_str())
            {
                nearest_shell = Some(*p);
            }
            continue;
        }
        return Some(pretty(&p.name));
    }
    nearest_shell.map(|p| pretty(&p.name))
}

/// Interactive agent sessions in a process snapshot: one per session (the top-most process of an
/// agent, not its helper or child processes).
pub fn find_agents(procs: &[Proc]) -> Vec<RunningAgent> {
    let by_pid: HashMap<u32, &Proc> = procs.iter().map(|p| (p.pid, p)).collect();
    let ancestors_of = |p: &Proc| {
        let mut out: Vec<&Proc> = Vec::new();
        let mut cur = p.parent;
        let mut child_start = p.start;
        while let Some(pid) = cur {
            // Stop on loops and on a parent that started after its child (its PID was reused).
            let Some(a) = by_pid.get(&pid) else { break };
            if out.iter().any(|x| x.pid == pid) || out.len() > 32 || a.start > child_start {
                break;
            }
            out.push(a);
            child_start = a.start;
            cur = a.parent;
        }
        out
    };
    let mut found = Vec::new();
    for p in procs {
        let Some((provider, args)) = identify(p) else {
            continue;
        };
        let ancestors = ancestors_of(p);
        // A helper or child of the same agent (e.g. node → native binary) is part of that session.
        if ancestors
            .iter()
            .any(|a| identify(a).is_some_and(|(id, _)| id == provider))
        {
            continue;
        }
        if !interactive(provider, &args) {
            continue;
        }
        found.push(RunningAgent {
            provider,
            pid: p.pid,
            cwd: p.cwd.as_ref().map(|c| {
                // Windows reports the folder with a final separator ("C:\work\"); keep roots as they are.
                let s = c.to_string_lossy();
                let t = s.trim_end_matches(['\\', '/']);
                if t.is_empty() || t.ends_with(':') {
                    s.into_owned()
                } else {
                    t.to_string()
                }
            }),
            start: p.start,
            launcher: launcher(&ancestors),
            session_id: session_id(provider, &args),
            ancestors: ancestors.iter().map(|a| a.pid).collect(),
            ancestor_exes: ancestors.iter().filter_map(|a| a.exe.clone()).collect(),
        });
    }
    found.sort_by_key(|a| a.start);
    found
}

/// Snapshot of the processes that can be agents (and all parents, for the launcher).
pub fn snapshot() -> Vec<Proc> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    // Arguments and working folder only for candidates (reading them for every process is slow).
    let candidates: Vec<Pid> = sys
        .processes()
        .iter()
        .filter(|(_, p)| {
            let n = stem(&p.name().to_string_lossy());
            ["claude", "codex", "gemini", "opencode"].contains(&n.as_str())
                || RUNTIMES.contains(&n.as_str())
        })
        .map(|(pid, _)| *pid)
        .collect();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&candidates),
        false,
        ProcessRefreshKind::nothing()
            .with_cmd(UpdateKind::Always)
            .with_cwd(UpdateKind::Always),
    );
    sys.processes()
        .iter()
        .map(|(pid, p)| Proc {
            pid: pid.as_u32(),
            parent: p.parent().map(|x| x.as_u32()),
            name: p.name().to_string_lossy().into_owned(),
            exe: p.exe().map(PathBuf::from),
            cmd: p
                .cmd()
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect(),
            cwd: p.cwd().map(PathBuf::from),
            start: p.start_time(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, parent: Option<u32>, name: &str, cmd: &[&str]) -> Proc {
        Proc {
            pid,
            parent,
            name: name.into(),
            exe: None,
            cmd: cmd.iter().map(|s| s.to_string()).collect(),
            cwd: Some(PathBuf::from(format!("C:/work/{pid}"))),
            start: 100 + pid as u64,
        }
    }

    #[test]
    fn finds_each_agent_once_with_its_launcher() {
        let procs = vec![
            proc(1, None, "explorer.exe", &["explorer.exe"]),
            // Claude started by another session manager.
            proc(10, Some(1), "Claude Sessions.exe", &["Claude Sessions.exe"]),
            proc(
                11,
                Some(10),
                "claude.exe",
                &[
                    "claude.exe",
                    "--settings",
                    "x.json",
                    "--resume",
                    "86052e99-3887-4e29-b1e3-2aee4d98d5e7",
                ],
            ),
            // Codex from Windows Terminal → PowerShell → codex.cmd → node codex.js → codex.exe (child of the same agent).
            proc(20, Some(1), "WindowsTerminal.exe", &["wt.exe"]),
            proc(21, Some(20), "pwsh.exe", &["pwsh.exe"]),
            proc(22, Some(21), "cmd.exe", &["cmd.exe", "/c", "codex.cmd"]),
            proc(
                23,
                Some(22),
                "node.exe",
                &[
                    "node.exe",
                    "C:/npm/node_modules/@openai/codex/bin/codex.js",
                    "resume",
                    "abc-123",
                ],
            ),
            proc(
                24,
                Some(23),
                "codex.exe",
                &["codex.exe", "resume", "abc-123"],
            ),
            // Gemini typed in a plain Command Prompt opened from the desktop.
            proc(30, Some(1), "cmd.exe", &["cmd.exe"]),
            proc(
                31,
                Some(30),
                "node.exe",
                &[
                    "node",
                    "--no-warnings",
                    "C:\\npm\\node_modules\\@google\\gemini-cli\\dist\\index.js",
                ],
            ),
            // OpenCode in VS Code's terminal, with its server child.
            proc(40, Some(1), "Code.exe", &["Code.exe"]),
            proc(41, Some(40), "powershell.exe", &["powershell.exe"]),
            proc(
                42,
                Some(41),
                "opencode.exe",
                &["opencode.exe", "--session", "ses_9x"],
            ),
            proc(43, Some(42), "opencode.exe", &["opencode.exe", "serve"]),
            // Not sessions: one-shot prompts, maintenance, an unrelated node script.
            proc(
                50,
                Some(1),
                "claude.exe",
                &["claude.exe", "-p", "summarize"],
            ),
            proc(
                51,
                Some(1),
                "claude.exe",
                &["claude.exe", "agents", "--json"],
            ),
            proc(52, Some(1), "codex.exe", &["codex.exe", "exec", "fix it"]),
            proc(53, Some(1), "node.exe", &["node.exe", "server.js"]),
            proc(
                54,
                Some(1),
                "opencode.exe",
                &["opencode.exe", "run", "hello"],
            ),
            proc(55, Some(1), "opencode.exe", &["opencode.exe", "--version"]),
            proc(
                56,
                Some(1),
                "node.exe",
                &[
                    "node.exe",
                    "C:/npm/node_modules/@google/gemini-cli/dist/index.js",
                    "--version",
                ],
            ),
        ];
        let found = find_agents(&procs);
        let summary: Vec<_> = found
            .iter()
            .map(|a| (a.provider, a.pid, a.launcher.clone(), a.session_id.clone()))
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    ProviderId::ClaudeCode,
                    11,
                    Some("Claude Sessions".into()),
                    Some("86052e99-3887-4e29-b1e3-2aee4d98d5e7".into())
                ),
                (
                    ProviderId::Codex,
                    23,
                    Some("Windows Terminal".into()),
                    Some("abc-123".into())
                ),
                (ProviderId::Gemini, 31, Some("Command Prompt".into()), None),
                (
                    ProviderId::OpenCode,
                    42,
                    Some("VS Code".into()),
                    Some("ses_9x".into())
                ),
            ]
        );
        assert_eq!(found[1].ancestors, vec![22, 21, 20, 1]);
        assert_eq!(found[0].cwd.as_deref(), Some("C:/work/11"));
    }

    #[test]
    fn launcher_is_the_nearest_shell_when_started_from_the_desktop_and_ignores_reused_parents() {
        let procs = vec![
            proc(1, None, "explorer.exe", &[]),
            proc(2, Some(1), "powershell.exe", &[]),
            proc(3, Some(2), "claude.exe", &["claude.exe"]),
        ];
        assert_eq!(
            find_agents(&procs)[0].launcher.as_deref(),
            Some("Windows PowerShell")
        );
        // The recorded parent PID now belongs to a newer process: not an ancestor.
        let mut reused = procs.clone();
        reused[1].start = 10_000;
        let a = &find_agents(&reused)[0];
        assert!(a.ancestors.is_empty());
        assert_eq!(a.launcher, None);
    }

    #[test]
    fn rejects_unsafe_session_ids() {
        assert_eq!(
            session_id(
                ProviderId::ClaudeCode,
                &["--resume".into(), "../etc".into()]
            ),
            None
        );
        assert_eq!(
            session_id(ProviderId::ClaudeCode, &["--resume=abc".into()]),
            Some("abc".into())
        );
    }

    #[test]
    fn snapshot_sees_this_process() {
        let me = std::process::id();
        assert!(snapshot().iter().any(|p| p.pid == me));
    }
}

#[cfg(test)]
mod live_probe {
    #[test]
    #[ignore]
    fn print_agents_on_this_machine() {
        let t = std::time::Instant::now();
        let snap = super::snapshot();
        let found = super::find_agents(&snap);
        eprintln!(
            "{} processes, {} agents, {:?}",
            snap.len(),
            found.len(),
            t.elapsed()
        );
        for a in found {
            eprintln!(
                "{:?} pid={} launcher={:?} id={:?} cwd={:?}",
                a.provider,
                a.pid,
                a.launcher,
                a.session_id.map(|s| s[..8.min(s.len())].to_string()),
                a.cwd
            );
        }
    }
}
