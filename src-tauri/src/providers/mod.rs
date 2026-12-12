//! Provider-independent agent abstraction.
//!
//! The generic session manager only knows about [`AgentProvider`], [`LaunchSpec`] and
//! [`AgentSignal`]. Everything CLI-specific lives in the adapters (`claude.rs`, `codex.rs`, `gemini.rs`,
//! `opencode.rs`).

pub mod claude;
pub mod codex;
pub mod detect;
pub mod gemini;
pub mod opencode;
pub mod shell;

use crate::error::AppResult;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderId {
    #[serde(rename = "claude-code")]
    ClaudeCode,
    #[serde(rename = "codex")]
    Codex,
    #[serde(rename = "gemini")]
    Gemini,
    #[serde(rename = "opencode")]
    OpenCode,
    /// A plain shell terminal (B.5): not an agent, not part of `ALL`.
    #[serde(rename = "shell")]
    Shell,
}

impl ProviderId {
    pub const ALL: [ProviderId; 4] = [
        ProviderId::ClaudeCode,
        ProviderId::Codex,
        ProviderId::Gemini,
        ProviderId::OpenCode,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            ProviderId::ClaudeCode => "claude-code",
            ProviderId::Codex => "codex",
            ProviderId::Gemini => "gemini",
            ProviderId::OpenCode => "opencode",
            ProviderId::Shell => "shell",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "claude-code" => Some(ProviderId::ClaudeCode),
            "codex" => Some(ProviderId::Codex),
            "gemini" => Some(ProviderId::Gemini),
            "opencode" => Some(ProviderId::OpenCode),
            "shell" => Some(ProviderId::Shell),
            _ => None,
        }
    }
}

/// What a provider can do, as established in docs/PROVIDER_CAPABILITIES.md.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCapabilities {
    pub preassigned_session_id: bool,
    pub resume: bool,
    pub fork_on_resume: bool,
    /// All main states (working / waiting / ready) are reported by documented events.
    pub precise_status: bool,
    /// Turn completion is reported by a documented event.
    pub turn_complete_event: bool,
    pub permission_request_event: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub id: ProviderId,
    pub display_name: &'static str,
    pub executable_name: &'static str,
    pub docs_url: &'static str,
    pub install_instructions: Vec<InstallStep>,
    pub capabilities: AgentCapabilities,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallStep {
    pub platform: &'static str,
    pub command: &'static str,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProviderDetection {
    pub provider: String,
    pub installed: bool,
    pub path: Option<String>,
    /// "custom" | "path" | "known-location"
    pub source: Option<String>,
    pub version: Option<String>,
    pub error: Option<String>,
    /// Whether provider-managed credentials appear to exist (never read, only presence-checked).
    pub auth_configured: Option<bool>,
}

/// Endpoint the hook relay reports to. Passed to child processes via environment variables.
#[derive(Debug, Clone)]
pub struct HookEndpoint {
    pub relay_executable: PathBuf,
    pub port: u16,
    pub token: String,
}

pub const ENV_PORT: &str = "DEVCOREPILOT_HOOK_PORT";
pub const ENV_TOKEN: &str = "DEVCOREPILOT_HOOK_TOKEN";
pub const ENV_SESSION: &str = "DEVCOREPILOT_SESSION_ID";
pub const ENV_PROVIDER: &str = "DEVCOREPILOT_PROVIDER";

#[derive(Debug, Clone, PartialEq)]
pub enum LaunchMode {
    New,
    /// Resume the provider session with this id.
    Resume(String),
    /// Start a new conversation copied from this provider session (the original is untouched).
    Fork(String),
}

pub struct LaunchContext<'a> {
    pub session_id: &'a str,
    pub executable: PathBuf,
    pub cwd: PathBuf,
    pub name: &'a str,
    pub mode: LaunchMode,
    pub hook: Option<&'a HookEndpoint>,
    pub data_dir: PathBuf,
    pub extra_args: &'a [String],
    /// First prompt, passed as the documented positional `[prompt]` argument (new sessions only).
    pub initial_prompt: Option<&'a str>,
    /// Capture usage and quotas through the provider's documented status source (Claude status line).
    pub capture_usage: bool,
    /// AI memory offered to a new session (consented, user-reviewable). Never on resume.
    pub memory_context: Option<String>,
    /// Expose the local read-only memory MCP server (`devcorepilot mcp-memory`) to the agent.
    pub memory_mcp: bool,
}

/// Launch settings the user can change (custom executable, extra arguments), checked when saved
/// and again at every launch (B.7): DevCorePilot never starts an agent in a mode that approves
/// actions on the user's behalf, whatever spelling is used (`--flag=value`, other case, short
/// options, config overrides), and only runs a custom executable named like the agent's.
pub fn check_launch_config(
    id: ProviderId,
    custom_path: Option<&str>,
    extra_args: &[String],
) -> Result<(), String> {
    if let Some(p) = custom_path {
        let exe = provider(id).info().executable_name;
        let stem = std::path::Path::new(p)
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !stem.starts_with(exe) {
            return Err(format!(
                "the custom executable must be the `{exe}` program (its file name starts with `{exe}`)"
            ));
        }
    }
    if extra_args.len() > 32 || extra_args.iter().any(|a| a.len() > 512) {
        return Err("too many or too long extra arguments".into());
    }
    let refuse = |a: &str| {
        Err(format!(
            "`{a}` is not allowed: DevCorePilot never starts an agent that approves actions on your behalf"
        ))
    };
    let lower: Vec<String> = extra_args.iter().map(|a| a.to_lowercase()).collect();
    for (i, a) in lower.iter().enumerate() {
        let value = a.split_once('=').map(|(_, v)| v);
        let next = lower.get(i + 1).map(String::as_str);
        let flag = a.split_once('=').map(|(f, _)| f).unwrap_or(a);
        let squashed: String = a
            .chars()
            .filter(|c| !matches!(c, '-' | '_' | '"' | '\''))
            .collect();
        let bad = [
            "dangerously",
            "yolo",
            "bypasspermissions",
            "dangerfullaccess",
            "fullauto",
        ]
        .iter()
        .any(|w| squashed.contains(w))
            || (matches!(flag, "-a" | "--ask-for-approval") && (value.or(next) == Some("never")))
            || (squashed.contains("approvalpolicy") && squashed.contains("never"))
            || (id == ProviderId::Gemini && a == "-y");
        if bad {
            // Show the value too when the option takes it as the next argument (for example "-a never").
            let shown = match (value, extra_args.get(i + 1)) {
                (None, Some(v)) if a.starts_with('-') && !v.starts_with('-') => {
                    format!("{} {v}", extra_args[i])
                }
                _ => extra_args[i].clone(),
            };
            return refuse(&shown);
        }
    }
    Ok(())
}

/// Claude Code options chosen for one session (documented `claude --help` options), kept with the
/// session so a resume starts it the same way. Never a mode that approves actions by itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchOptions {
    /// `--model`: an alias (`opus`, `sonnet`…) or a full model name.
    #[serde(default)]
    pub model: Option<String>,
    /// `--effort`: low, medium, high, xhigh, max.
    #[serde(default)]
    pub effort: Option<String>,
    /// `--permission-mode`: only modes where Claude still asks or only plans.
    #[serde(default)]
    pub permission_mode: Option<String>,
    /// `--add-dir`: more folders Claude can access.
    #[serde(default)]
    pub add_dirs: Vec<String>,
}

pub const EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];
/// `auto`, `dontAsk` and `bypassPermissions` are left out: in them Claude does not ask the user.
pub const PERMISSION_MODES: &[&str] = &["manual", "acceptEdits", "plan"];
const MAX_ADD_DIRS: usize = 8;

impl LaunchOptions {
    pub fn is_empty(&self) -> bool {
        self.model.is_none()
            && self.effort.is_none()
            && self.permission_mode.is_none()
            && self.add_dirs.is_empty()
    }

    /// Blank values removed, so an empty form stores nothing.
    pub fn normalized(self) -> Self {
        let clean = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        Self {
            model: clean(self.model),
            effort: clean(self.effort),
            permission_mode: clean(self.permission_mode),
            add_dirs: self
                .add_dirs
                .into_iter()
                .map(|d| d.trim().to_string())
                .filter(|d| !d.is_empty())
                .collect(),
        }
    }

    pub fn validate(&self, id: ProviderId) -> Result<(), String> {
        if self.is_empty() {
            return Ok(());
        }
        if id != ProviderId::ClaudeCode {
            return Err("launch options are only available for Claude Code".into());
        }
        if let Some(m) = &self.model {
            let ok = m.len() <= 80
                && !m.starts_with('-')
                && m.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-:[]/@".contains(c));
            if !ok {
                return Err(format!("'{m}' is not a model name"));
            }
        }
        if let Some(e) = &self.effort
            && !EFFORTS.contains(&e.as_str())
        {
            return Err(format!("unknown effort level '{e}'"));
        }
        if let Some(p) = &self.permission_mode
            && !PERMISSION_MODES.contains(&p.as_str())
        {
            return Err(format!(
                "permission mode '{p}' is not offered: DevCorePilot only starts Claude in a mode where it asks you"
            ));
        }
        if self.add_dirs.len() > MAX_ADD_DIRS {
            return Err(format!("at most {MAX_ADD_DIRS} extra folders"));
        }
        for d in &self.add_dirs {
            if d.len() > 1024 || !std::path::Path::new(d).is_dir() {
                return Err(format!("'{d}' is not a folder"));
            }
        }
        Ok(())
    }

    /// Command-line arguments, `=` forms so a variadic option never swallows the next argument.
    pub fn args(&self) -> Vec<String> {
        let mut v = Vec::new();
        if let Some(m) = &self.model {
            v.push(format!("--model={m}"));
        }
        if let Some(e) = &self.effort {
            v.push(format!("--effort={e}"));
        }
        if let Some(p) = &self.permission_mode {
            v.push(format!("--permission-mode={p}"));
        }
        for d in &self.add_dirs {
            v.push(format!("--add-dir={d}"));
        }
        v
    }
}

/// Positional prompt argument. A leading '-' would be parsed as an option, so it is guarded.
pub fn prompt_arg(p: &str) -> String {
    if p.starts_with('-') {
        format!(" {p}")
    } else {
        p.to_string()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Provider session id known at launch time (pre-assigned or resumed).
    pub provider_session_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Starting,
    Working,
    WaitingForInput,
    Ready,
    Stopped,
    Failed,
    Unknown,
}

impl SessionState {
    pub fn as_str(&self) -> &'static str {
        match self {
            SessionState::Starting => "starting",
            SessionState::Working => "working",
            SessionState::WaitingForInput => "waiting_for_input",
            SessionState::Ready => "ready",
            SessionState::Stopped => "stopped",
            SessionState::Failed => "failed",
            SessionState::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [
            SessionState::Starting,
            SessionState::Working,
            SessionState::WaitingForInput,
            SessionState::Ready,
            SessionState::Stopped,
            SessionState::Failed,
            SessionState::Unknown,
        ]
        .into_iter()
        .find(|st| st.as_str() == s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyKind {
    NeedsInput,
    TurnComplete,
    TurnFailed,
}

/// Normalized interpretation of one provider event (hook or notify payload).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentSignal {
    pub event_name: String,
    pub provider_session_id: Option<String>,
    /// New state; always `measured` because it comes from a documented event.
    pub state: Option<SessionState>,
    pub message: Option<String>,
    /// The user's prompt for this turn (documented hook fields), kept in the activity log and
    /// the full-text index, never shown as the agent's message.
    pub prompt: Option<String>,
    pub notify: Option<NotifyKind>,
    /// What the agent asks permission for (documented `tool_name` / `tool_input` hook fields),
    /// shown so the user knows what is waiting; never answered by DevCorePilot.
    pub permission: Option<PermissionAsk>,
    /// Tool the agent just used (documented `PostToolUse` fields), kept in the activity log.
    pub tool: Option<PermissionAsk>,
    /// Activity log detail only (e.g. what started a compaction), never shown as a message.
    pub note: Option<String>,
    /// A subagent started or stopped (documented `SubagentStart` / `SubagentStop`).
    pub subagent: Option<SubagentChange>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SubagentChange {
    /// id, type (e.g. "Explore").
    Start(String, String),
    Stop(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PermissionAsk {
    pub tool: String,
    /// The command, file, address or query the tool would act on, on one line, shortened.
    pub detail: Option<String>,
}

/// Longest permission detail kept (characters).
pub const PERMISSION_DETAIL_MAX: usize = 200;

/// Reads a permission request from the documented `tool_name` and `tool_input` fields.
pub fn permission_ask(p: &serde_json::Value) -> Option<PermissionAsk> {
    let tool = str_field(p, "tool_name")?.to_string();
    let input = p.get("tool_input");
    let detail = input.and_then(|i| {
        [
            "command",
            "file_path",
            "notebook_path",
            "path",
            "url",
            "query",
            "pattern",
            "description",
        ]
        .iter()
        .find_map(|k| str_field(i, k))
    });
    let detail = detail.map(|d| {
        let one_line = d.split_whitespace().collect::<Vec<_>>().join(" ");
        if one_line.chars().count() > PERMISSION_DETAIL_MAX {
            let cut: String = one_line.chars().take(PERMISSION_DETAIL_MAX - 1).collect();
            format!("{cut}…")
        } else {
            one_line
        }
    });
    Some(PermissionAsk {
        tool,
        detail: detail.filter(|d| !d.is_empty()),
    })
}

/// A path inside the session folder is shown relative to it (`src/main.rs`); anything else as is.
pub fn relative_detail(detail: &str, cwd: &str) -> String {
    let norm = |p: &str| {
        let s = p.replace('\\', "/");
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    let base = norm(cwd).trim_end_matches('/').to_string();
    let d = norm(detail);
    if !base.is_empty()
        && d.len() > base.len() + 1
        && d.starts_with(&base)
        && d.as_bytes()[base.len()] == b'/'
    {
        // Same byte length after normalization (ASCII-only changes), so the original can be cut.
        if let Some(rest) = detail.get(base.len() + 1..) {
            return rest.to_string();
        }
    }
    detail.to_string()
}

pub trait AgentProvider: Send + Sync {
    fn info(&self) -> ProviderInfo;
    fn id(&self) -> ProviderId {
        self.info().id
    }
    /// Build the argv/env for a launch. Must not use a shell.
    fn build_launch(&self, ctx: &LaunchContext) -> AppResult<LaunchSpec>;
    /// Interpret a hook / notify JSON payload.
    fn interpret_event(&self, payload: &serde_json::Value) -> Option<AgentSignal>;
    /// Presence check of provider-managed credentials (no content is read).
    fn auth_configured(&self) -> Option<bool>;
    /// Whether a signal belongs to the session's main conversation (and not to an auxiliary
    /// thread the provider runs internally). `known` is the provider session id already recorded.
    fn belongs_to_session(
        &self,
        _sig: &AgentSignal,
        _known: Option<&str>,
        _cwd: &std::path::Path,
    ) -> bool {
        true
    }
}

pub fn provider(id: ProviderId) -> &'static dyn AgentProvider {
    match id {
        ProviderId::ClaudeCode => &claude::ClaudeCodeAdapter,
        ProviderId::Codex => &codex::CodexAdapter,
        ProviderId::Gemini => &gemini::GeminiAdapter,
        ProviderId::OpenCode => &opencode::OpenCodeAdapter,
        ProviderId::Shell => &shell::ShellAdapter,
    }
}

/// Common environment for every launched agent so the relay can reach us.
pub fn hook_env(ctx: &LaunchContext, provider: ProviderId) -> Vec<(String, String)> {
    let mut env = vec![
        (ENV_SESSION.into(), ctx.session_id.to_string()),
        (ENV_PROVIDER.into(), provider.as_str().into()),
    ];
    if let Some(h) = ctx.hook {
        env.push((ENV_PORT.into(), h.port.to_string()));
        // Per-session token (B.7): the server secret itself is never given to an agent.
        env.push((
            ENV_TOKEN.into(),
            crate::hooks::session_token(&h.token, ctx.session_id),
        ));
    }
    env
}

pub fn str_field<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// Executable providing `mcp-memory` (the hook relay executable, i.e. this app or the host copy).
pub fn memory_mcp_executable(ctx: &LaunchContext) -> Option<PathBuf> {
    ctx.hook
        .map(|h| h.relay_executable.clone())
        .or_else(|| std::env::current_exe().ok())
}

/// Tests launch a real shell as a fake agent: it is copied once under the agent's executable
/// name, since launches only accept a custom executable named like the agent (B.7).
#[cfg(test)]
pub fn test_agent_copy(real: &str) -> String {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let dir = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("dcp-test-agents-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    });
    let name = if cfg!(windows) { "codex.exe" } else { "codex" };
    let dest = dir.join(name);
    if !dest.is_file() {
        let tmp = dir.join(format!("{name}.{}", uuid::Uuid::new_v4().simple()));
        std::fs::copy(real, &tmp).unwrap();
        let _ = std::fs::rename(&tmp, &dest);
    }
    dest.to_string_lossy().into_owned()
}

/// A fake agent for tests: `(custom executable, extra arguments)` that runs `exe args…` whatever
/// options the Codex adapter puts in front. Windows: a copy of the shell named `codex.exe` (cmd
/// ignores the leading options). Unix: an executable `codex` script that ignores its arguments.
#[cfg(test)]
pub fn test_agent(exe: &str, args: &[String]) -> (String, Vec<String>) {
    if cfg!(windows) {
        return (test_agent_copy(exe), args.to_vec());
    }
    let dir = std::env::temp_dir()
        .join(format!("dcp-test-agents-{}", std::process::id()))
        .join(uuid::Uuid::new_v4().simple().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let q = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    let line: Vec<String> = std::iter::once(exe)
        .chain(args.iter().map(String::as_str))
        .map(q)
        .collect();
    let file = dir.join("codex");
    std::fs::write(&file, format!("#!/bin/sh\nexec {}\n", line.join(" "))).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    (file.to_string_lossy().into_owned(), vec![])
}

#[cfg(test)]
mod launch_config_tests {
    #[test]
    fn launch_options_are_checked_and_become_documented_arguments() {
        use super::{LaunchOptions, ProviderId};
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_string_lossy().into_owned();
        let o = LaunchOptions {
            model: Some("claude-opus-5-5[1m]".into()),
            effort: Some("xhigh".into()),
            permission_mode: Some("acceptEdits".into()),
            add_dirs: vec![d.clone()],
        };
        assert!(o.validate(ProviderId::ClaudeCode).is_ok());
        assert_eq!(
            o.args(),
            vec![
                "--model=claude-opus-5-5[1m]".to_string(),
                "--effort=xhigh".into(),
                "--permission-mode=acceptEdits".into(),
                format!("--add-dir={d}"),
            ]
        );
        // Only Claude Code takes them; an empty set is fine for any agent.
        assert!(o.validate(ProviderId::Codex).is_err());
        assert!(LaunchOptions::default().validate(ProviderId::Codex).is_ok());
        let bad = |f: fn(&mut LaunchOptions)| {
            let mut x = LaunchOptions::default();
            f(&mut x);
            x.validate(ProviderId::ClaudeCode).is_err()
        };
        for mode in ["auto", "dontAsk", "bypassPermissions", "default"] {
            let x = LaunchOptions {
                permission_mode: Some(mode.into()),
                ..Default::default()
            };
            assert!(x.validate(ProviderId::ClaudeCode).is_err(), "{mode}");
        }
        assert!(bad(
            |x| x.model = Some("--dangerously-skip-permissions".into())
        ));
        assert!(bad(|x| x.model = Some("opus --x".into())));
        assert!(bad(|x| x.effort = Some("huge".into())));
        assert!(bad(|x| x.add_dirs = vec!["Z:/no/such/folder/dcp".into()]));
        // Blank fields are dropped.
        let n = LaunchOptions {
            model: Some("  ".into()),
            add_dirs: vec![" ".into()],
            ..Default::default()
        }
        .normalized();
        assert!(n.is_empty());
    }

    use super::*;

    fn check(id: ProviderId, args: &[&str]) -> Result<(), String> {
        let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        check_launch_config(id, None, &v)
    }

    #[test]
    fn refuses_every_spelling_of_unattended_approval() {
        let c = ProviderId::ClaudeCode;
        let x = ProviderId::Codex;
        for (id, args) in [
            (c, vec!["--dangerously-skip-permissions"]),
            (c, vec!["--DANGEROUSLY-skip-permissions=true"]),
            (c, vec!["--allow-dangerously-skip-permissions"]),
            (c, vec!["--permission-mode", "bypassPermissions"]),
            (c, vec!["--permission-mode=bypassPermissions"]),
            (x, vec!["--dangerously-bypass-approvals-and-sandbox"]),
            (x, vec!["--full-auto"]),
            (x, vec!["-a", "never"]),
            (x, vec!["--ask-for-approval=never"]),
            (x, vec!["--sandbox", "danger-full-access"]),
            (x, vec!["-c", "approval_policy=\"never\""]),
            (x, vec!["-c", "sandbox_mode='danger-full-access'"]),
            (ProviderId::Gemini, vec!["--yolo"]),
            (ProviderId::Gemini, vec!["--approval-mode=yolo"]),
            (ProviderId::Gemini, vec!["-y"]),
        ] {
            assert!(check(id, &args).is_err(), "{args:?} must be refused");
        }
    }

    #[test]
    fn keeps_ordinary_options_and_checks_the_custom_executable() {
        assert!(check(ProviderId::ClaudeCode, &["--model", "sonnet", "--verbose"]).is_ok());
        assert!(
            check(
                ProviderId::Codex,
                &["-a", "on-request", "-c", "model=gpt-6-luna"]
            )
            .is_ok()
        );
        assert!(
            check(ProviderId::OpenCode, &["-y"]).is_ok(),
            "-y is Gemini's yolo only"
        );
        let ok = check_launch_config(ProviderId::Codex, Some("C:/npm/codex.cmd"), &[]);
        assert!(ok.is_ok());
        let bad = check_launch_config(ProviderId::Codex, Some("C:/Windows/System32/cmd.exe"), &[]);
        assert!(bad.is_err());
    }
}
