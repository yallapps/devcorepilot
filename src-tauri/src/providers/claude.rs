//! Claude Code adapter.
//!
//! Documented mechanisms used (see docs/PROVIDER_CAPABILITIES.md):
//! - `--session-id <uuid>` to pre-assign the conversation id,
//! - `--resume <id>` to resume,
//! - `-n/--name` display name,
//! - `--settings <file>` to inject hooks for this invocation only (hooks merge with user hooks).

use super::*;
use crate::error::AppError;

pub struct ClaudeCodeAdapter;

/// Hook events DevCorePilot subscribes to. Each maps to a status transition.
pub const HOOK_EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "PermissionRequest",
    "PostToolUse",
    "Notification",
    "Stop",
    "StopFailure",
    "SessionEnd",
];

const TOOL_EVENTS: &[&str] = &["PermissionRequest", "PostToolUse"];

/// Command line executed by Claude Code for each hook. The relay reads its routing
/// information from environment variables inherited from the agent process, so the
/// command contains no secrets and no per-session data.
pub fn relay_command(relay: &Path) -> String {
    let p = relay.to_string_lossy().replace('\\', "/");
    format!("\"{p}\" hook-relay")
}

use std::path::Path;

pub fn hook_settings(relay: &Path) -> serde_json::Value {
    let cmd = relay_command(relay);
    let mut hooks = serde_json::Map::new();
    for ev in HOOK_EVENTS {
        let mut entry = serde_json::json!({
            "hooks": [{ "type": "command", "command": cmd, "timeout": 10 }]
        });
        if TOOL_EVENTS.contains(ev) {
            entry["matcher"] = serde_json::json!("*");
        }
        hooks.insert((*ev).to_string(), serde_json::json!([entry]));
    }
    serde_json::json!({ "hooks": hooks })
}

impl AgentProvider for ClaudeCodeAdapter {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ProviderId::ClaudeCode,
            display_name: "Claude Code",
            executable_name: "claude",
            docs_url: "https://code.claude.com/docs/en/setup",
            install_instructions: vec![
                InstallStep {
                    platform: "windows",
                    command: "irm https://claude.ai/install.ps1 | iex",
                },
                InstallStep {
                    platform: "macos",
                    command: "curl -fsSL https://claude.ai/install.sh | bash",
                },
                InstallStep {
                    platform: "linux",
                    command: "curl -fsSL https://claude.ai/install.sh | bash",
                },
                InstallStep {
                    platform: "any",
                    command: "npm install -g @anthropic-ai/claude-code",
                },
            ],
            capabilities: AgentCapabilities {
                preassigned_session_id: true,
                resume: true,
                fork_on_resume: true,
                precise_status: true,
                turn_complete_event: true,
                permission_request_event: true,
            },
        }
    }

    fn build_launch(&self, ctx: &LaunchContext) -> AppResult<LaunchSpec> {
        let mut args: Vec<String> = Vec::new();
        let provider_session_id = match &ctx.mode {
            LaunchMode::New => {
                let id = ctx.session_id.to_string();
                // DevCorePilot session ids are UUID v4, valid for --session-id.
                uuid::Uuid::parse_str(&id)
                    .map_err(|_| AppError::Validation("session id must be a UUID".into()))?;
                args.push("--session-id".into());
                args.push(id.clone());
                if !ctx.name.trim().is_empty() {
                    args.push("--name".into());
                    args.push(ctx.name.trim().to_string());
                }
                id
            }
            LaunchMode::Resume(id) => {
                args.push("--resume".into());
                args.push(id.clone());
                id.clone()
            }
        };
        if let Some(h) = ctx.hook {
            // --settings is not restored on resume, so it is passed on every launch.
            let dir = ctx.data_dir.join("hooks");
            std::fs::create_dir_all(&dir)?;
            let file = dir.join("claude-settings.json");
            let content = serde_json::to_string_pretty(&hook_settings(&h.relay_executable))?;
            if std::fs::read_to_string(&file).ok().as_deref() != Some(content.as_str()) {
                std::fs::write(&file, content)?;
            }
            args.push("--settings".into());
            args.push(file.to_string_lossy().into_owned());
        }
        args.extend(ctx.extra_args.iter().cloned());
        if let (LaunchMode::New, Some(p)) = (
            &ctx.mode,
            ctx.initial_prompt.filter(|p| !p.trim().is_empty()),
        ) {
            args.push(prompt_arg(p));
        }
        Ok(LaunchSpec {
            program: ctx.executable.clone(),
            args,
            env: hook_env(ctx, ProviderId::ClaudeCode),
            provider_session_id: Some(provider_session_id),
        })
    }

    fn interpret_event(&self, p: &serde_json::Value) -> Option<AgentSignal> {
        let event = str_field(p, "hook_event_name")?.to_string();
        let mut sig = AgentSignal {
            event_name: event.clone(),
            provider_session_id: str_field(p, "session_id").map(str::to_string),
            ..Default::default()
        };
        // Hooks fired inside subagents must not change the main session state.
        if p.get("agent_id").is_some() && event != "Notification" && event != "PermissionRequest" {
            return Some(sig);
        }
        match event.as_str() {
            "SessionStart" => sig.state = Some(SessionState::Ready),
            "UserPromptSubmit" | "PostToolUse" => sig.state = Some(SessionState::Working),
            "PermissionRequest" => {
                sig.state = Some(SessionState::WaitingForInput);
                sig.message =
                    str_field(p, "tool_name").map(|t| format!("Permission requested: {t}"));
                sig.notify = Some(NotifyKind::NeedsInput);
            }
            "Notification" => {
                sig.message = str_field(p, "message").map(str::to_string);
                match str_field(p, "notification_type").unwrap_or("") {
                    "permission_prompt"
                    | "elicitation_dialog"
                    | "elicitation_url_dialog"
                    | "agent_needs_input" => {
                        sig.state = Some(SessionState::WaitingForInput);
                        sig.notify = Some(NotifyKind::NeedsInput);
                    }
                    "idle_prompt" => sig.state = Some(SessionState::Ready),
                    _ => {}
                }
            }
            "Stop" => {
                sig.state = Some(SessionState::Ready);
                sig.message = str_field(p, "last_assistant_message").map(str::to_string);
                sig.notify = Some(NotifyKind::TurnComplete);
            }
            "StopFailure" => {
                sig.state = Some(SessionState::Ready);
                sig.message = Some("The last turn ended with an API error".into());
                sig.notify = Some(NotifyKind::TurnFailed);
            }
            _ => {}
        }
        Some(sig)
    }

    fn auth_configured(&self) -> Option<bool> {
        if std::env::var_os("ANTHROPIC_API_KEY").is_some() {
            return Some(true);
        }
        let base = std::env::var_os("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .or_else(|| home_dir().map(|h| h.join(".claude")))?;
        if base.join(".credentials.json").is_file() {
            return Some(true);
        }
        // macOS stores credentials in the Keychain, which we deliberately do not query.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx<'a>(mode: LaunchMode, hook: Option<&'a HookEndpoint>, dir: &Path) -> LaunchContext<'a> {
        LaunchContext {
            session_id: "4b6f0a43-8a7b-4f5e-9d61-1d7f8d9b2c11",
            executable: PathBuf::from("claude"),
            cwd: PathBuf::from("."),
            name: "Refactor auth",
            mode,
            hook,
            data_dir: dir.to_path_buf(),
            extra_args: &[],
            initial_prompt: None,
        }
    }

    #[test]
    fn initial_prompt_is_last_positional_and_guarded() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = ctx(LaunchMode::New, None, dir.path());
        c.initial_prompt = Some("-fix the build");
        let spec = ClaudeCodeAdapter.build_launch(&c).unwrap();
        assert_eq!(spec.args.last().unwrap(), " -fix the build");
    }

    #[test]
    fn new_session_preassigns_id_and_injects_settings() {
        let dir = tempfile::tempdir().unwrap();
        let hook = HookEndpoint {
            relay_executable: PathBuf::from("C:\\Program Files\\DCP\\dcp.exe"),
            port: 4000,
            token: "t".into(),
        };
        let spec = ClaudeCodeAdapter
            .build_launch(&ctx(LaunchMode::New, Some(&hook), dir.path()))
            .unwrap();
        assert_eq!(
            &spec.args[..2],
            &["--session-id", "4b6f0a43-8a7b-4f5e-9d61-1d7f8d9b2c11"]
        );
        assert!(spec.args.contains(&"--settings".to_string()));
        assert_eq!(
            spec.provider_session_id.as_deref(),
            Some("4b6f0a43-8a7b-4f5e-9d61-1d7f8d9b2c11")
        );
        let settings: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dir.path().join("hooks/claude-settings.json")).unwrap(),
        )
        .unwrap();
        let cmd = settings["hooks"]["Stop"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        assert_eq!(cmd, "\"C:/Program Files/DCP/dcp.exe\" hook-relay");
        assert!(spec.env.iter().any(|(k, v)| k == ENV_PORT && v == "4000"));
    }

    #[test]
    fn resume_uses_resume_flag() {
        let dir = tempfile::tempdir().unwrap();
        let spec = ClaudeCodeAdapter
            .build_launch(&ctx(LaunchMode::Resume("abc".into()), None, dir.path()))
            .unwrap();
        assert_eq!(spec.args, vec!["--resume", "abc"]);
    }

    #[test]
    fn maps_documented_events() {
        let a = ClaudeCodeAdapter;
        let s = a.interpret_event(&json!({"hook_event_name":"Notification","notification_type":"permission_prompt","message":"Allow Bash?","session_id":"x"})).unwrap();
        assert_eq!(s.state, Some(SessionState::WaitingForInput));
        assert_eq!(s.notify, Some(NotifyKind::NeedsInput));
        assert_eq!(s.provider_session_id.as_deref(), Some("x"));
        let s = a
            .interpret_event(&json!({"hook_event_name":"Stop","last_assistant_message":"Done"}))
            .unwrap();
        assert_eq!(s.state, Some(SessionState::Ready));
        assert_eq!(s.message.as_deref(), Some("Done"));
        let s = a
            .interpret_event(&json!({"hook_event_name":"UserPromptSubmit"}))
            .unwrap();
        assert_eq!(s.state, Some(SessionState::Working));
        let s = a
            .interpret_event(&json!({"hook_event_name":"PostToolUse","agent_id":"sub"}))
            .unwrap();
        assert_eq!(s.state, None, "subagent events don't change main state");
        assert!(a.interpret_event(&json!({"foo":1})).is_none());
    }
}
