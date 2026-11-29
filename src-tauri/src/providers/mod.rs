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
        env.push((ENV_TOKEN.into(), h.token.clone()));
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
