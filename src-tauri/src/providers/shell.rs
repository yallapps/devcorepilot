//! Plain shell terminals (B.5): PowerShell, cmd, WSL, Git Bash, bash, zsh, fish next to the agents.
//!
//! A shell is not an agent: it has no documented events, so DevCorePilot reports only what it
//! measures itself — the process is running, or it ended with an exit code. Nothing is inferred
//! from the screen, no hook or notify is injected, there is no resume, memory or queue.

use super::{
    AgentCapabilities, AgentProvider, AgentSignal, LaunchContext, LaunchSpec, ProviderId,
    ProviderInfo,
};
use crate::error::{AppError, AppResult};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ShellInfo {
    /// Stable id stored with the session (`powershell`, `pwsh`, `cmd`, `wsl`, `git-bash`, `bash`,
    /// `zsh`, `fish`, `sh`).
    pub id: String,
    pub label: String,
    pub program: String,
    pub args: Vec<String>,
    /// The user's login shell (`$SHELL`) or the platform default.
    pub default: bool,
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        vec![".exe".into()]
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&path).find_map(|dir| {
        exts.iter()
            .map(|e| dir.join(format!("{name}{e}")))
            .find(|p| p.is_file())
    })
}

fn info(id: &str, label: &str, program: &Path, args: &[&str]) -> ShellInfo {
    ShellInfo {
        id: id.into(),
        label: label.into(),
        program: program.to_string_lossy().into_owned(),
        args: args.iter().map(|s| s.to_string()).collect(),
        default: false,
    }
}

/// Shells installed on this computer, the default one first.
pub fn available() -> Vec<ShellInfo> {
    let mut v = Vec::new();
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let sys = root.join("System32");
        let ps = sys.join(r"WindowsPowerShell\v1.0\powershell.exe");
        if ps.is_file() {
            v.push(info("powershell", "Windows PowerShell", &ps, &["-NoLogo"]));
        }
        if let Some(p) = which("pwsh") {
            v.push(info("pwsh", "PowerShell 7", &p, &["-NoLogo"]));
        }
        let cmd = std::env::var_os("ComSpec")
            .map(PathBuf::from)
            .unwrap_or_else(|| sys.join("cmd.exe"));
        if cmd.is_file() {
            v.push(info("cmd", "Command Prompt", &cmd, &[]));
        }
        let wsl = sys.join("wsl.exe");
        if wsl.is_file() {
            v.push(info("wsl", "WSL (default distribution)", &wsl, &[]));
        }
        let git_bash = [
            std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join(r"Git\bin\bash.exe")),
            std::env::var_os("LOCALAPPDATA")
                .map(|p| PathBuf::from(p).join(r"Programs\Git\bin\bash.exe")),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.is_file());
        if let Some(p) = git_bash {
            v.push(info("git-bash", "Git Bash", &p, &["--login", "-i"]));
        }
        if let Some(first) = v.first_mut() {
            first.default = true;
        }
    } else {
        for (id, label, args) in [
            ("bash", "bash", &["-l"][..]),
            ("zsh", "zsh", &["-l"][..]),
            ("fish", "fish", &["-l"][..]),
            ("sh", "sh", &[][..]),
        ] {
            if let Some(p) = which(id) {
                v.push(info(id, label, &p, args));
            }
        }
        let login = std::env::var("SHELL").ok();
        let login_id = login
            .as_deref()
            .and_then(|s| Path::new(s).file_name())
            .map(|n| n.to_string_lossy().into_owned());
        if let Some(i) = v.iter().position(|s| Some(&s.id) == login_id.as_ref()) {
            let mut s = v.remove(i);
            s.default = true;
            v.insert(0, s);
        } else if let Some(first) = v.first_mut() {
            first.default = true;
        }
    }
    v
}

pub fn find(id: &str) -> AppResult<ShellInfo> {
    available()
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| AppError::Validation(format!("shell not available on this computer: {id}")))
}

pub struct ShellAdapter;

impl AgentProvider for ShellAdapter {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ProviderId::Shell,
            display_name: "Terminal",
            executable_name: "",
            docs_url: "",
            install_instructions: vec![],
            capabilities: AgentCapabilities {
                preassigned_session_id: false,
                resume: false,
                fork_on_resume: false,
                precise_status: false,
                turn_complete_event: false,
                permission_request_event: false,
            },
        }
    }

    /// `ctx.executable` is the shell program and `ctx.extra_args` its arguments (from
    /// [`find`]); a shell gets no hook variables and no prompt.
    fn build_launch(&self, ctx: &LaunchContext) -> AppResult<LaunchSpec> {
        Ok(LaunchSpec {
            program: ctx.executable.clone(),
            args: ctx.extra_args.to_vec(),
            env: vec![],
            provider_session_id: None,
        })
    }

    fn interpret_event(&self, _payload: &serde_json::Value) -> Option<AgentSignal> {
        None
    }

    fn auth_configured(&self) -> Option<bool> {
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_at_least_one_existing_shell_with_a_single_default() {
        let v = available();
        assert!(!v.is_empty());
        assert_eq!(v.iter().filter(|s| s.default).count(), 1);
        assert!(v[0].default);
        for s in &v {
            assert!(Path::new(&s.program).is_file(), "{s:?}");
            assert_eq!(find(&s.id).unwrap(), *s);
        }
        assert!(find("not-a-shell").is_err());
        if cfg!(windows) {
            assert!(v.iter().any(|s| s.id == "cmd"));
        }
    }
}
