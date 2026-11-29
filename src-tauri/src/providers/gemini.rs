//! Google Gemini CLI adapter (B.1).
//!
//! Documented mechanisms used (see docs/PROVIDER_CAPABILITIES.md):
//! - `-i/--prompt-interactive <prompt>`: first prompt, staying interactive,
//! - `--resume <session UUID>`: resume a session of the current project,
//! - lifecycle hooks (`SessionStart`, `BeforeAgent`, `AfterAgent`, `AfterTool`, `Notification`,
//!   `SessionEnd`) whose JSON payload on stdin carries `session_id` and `hook_event_name`,
//! - `GEMINI_CLI_SYSTEM_SETTINGS_PATH`: settings file for this invocation only. DevCorePilot
//!   points it to a generated copy of the administrator's system settings (if any) plus its hooks
//!   and memory MCP server, so the user's own `~/.gemini/settings.json` is never modified.
//!
//! Not used on purpose: `--skip-trust` / `GEMINI_CLI_TRUST_WORKSPACE` (the folder-trust dialog is
//! the user's to answer), `--approval-mode yolo` (never approve on the user's behalf).

use super::*;
use crate::error::AppError;
use std::path::Path;

pub struct GeminiAdapter;

/// Hook events DevCorePilot subscribes to.
pub const HOOK_EVENTS: &[&str] = &[
    "SessionStart",
    "BeforeAgent",
    "AfterAgent",
    "AfterTool",
    "Notification",
    "SessionEnd",
];

/// Documented environment variable naming the system settings file.
pub const ENV_SYSTEM_SETTINGS: &str = "GEMINI_CLI_SYSTEM_SETTINGS_PATH";

/// Documented default location of the system settings file.
pub fn default_system_settings() -> PathBuf {
    if cfg!(windows) {
        let base = std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\ProgramData"));
        base.join("gemini-cli").join("settings.json")
    } else if cfg!(target_os = "macos") {
        PathBuf::from("/Library/Application Support/GeminiCli/settings.json")
    } else {
        PathBuf::from("/etc/gemini-cli/settings.json")
    }
}

/// The system settings currently in effect (the override variable, else the default path).
fn current_system_settings() -> PathBuf {
    std::env::var_os(ENV_SYSTEM_SETTINGS)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(default_system_settings)
}

pub fn gemini_home() -> Option<PathBuf> {
    std::env::var_os("GEMINI_CLI_HOME")
        .map(PathBuf::from)
        .or_else(home_dir)
        .map(|h| h.join(".gemini"))
}

/// Build the settings for this invocation: the administrator's settings (kept as they are) with
/// DevCorePilot's hook entries appended and its memory MCP server added. Returns an error if the
/// existing system settings cannot be read as JSON: in that case nothing is injected rather than
/// replacing a policy we cannot preserve.
pub fn launch_settings(
    base: Option<&str>,
    relay: Option<&Path>,
    mcp: Option<(&Path, &Path)>,
) -> Result<serde_json::Value, String> {
    let mut root = match base.map(str::trim).filter(|s| !s.is_empty()) {
        Some(text) => match serde_json::from_str::<serde_json::Value>(text) {
            Ok(v @ serde_json::Value::Object(_)) => v,
            _ => return Err("the system settings file is not plain JSON".into()),
        },
        None => serde_json::json!({}),
    };
    let obj = root.as_object_mut().expect("object");
    if let Some(relay) = relay {
        let cmd = super::claude::relay_command(relay);
        let hooks = obj.entry("hooks").or_insert_with(|| serde_json::json!({}));
        let Some(hooks) = hooks.as_object_mut() else {
            return Err("`hooks` in the system settings is not an object".into());
        };
        for ev in HOOK_EVENTS {
            let list = hooks
                .entry(ev.to_string())
                .or_insert_with(|| serde_json::json!([]));
            let Some(list) = list.as_array_mut() else {
                return Err(format!("`hooks.{ev}` in the system settings is not a list"));
            };
            list.push(serde_json::json!({
                "hooks": [{ "type": "command", "name": "devcorepilot", "command": cmd, "timeout": 10000 }]
            }));
        }
    }
    if let Some((exe, data_dir)) = mcp {
        let servers = obj
            .entry("mcpServers")
            .or_insert_with(|| serde_json::json!({}));
        let Some(servers) = servers.as_object_mut() else {
            return Err("`mcpServers` in the system settings is not an object".into());
        };
        servers.insert(
            crate::mcp::SERVER_NAME.to_string(),
            serde_json::json!({
                "command": exe.to_string_lossy(),
                "args": ["mcp-memory", "--data-dir", data_dir.to_string_lossy()]
            }),
        );
    }
    Ok(root)
}

impl AgentProvider for GeminiAdapter {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ProviderId::Gemini,
            display_name: "Gemini CLI",
            executable_name: "gemini",
            docs_url: "https://github.com/google-gemini/gemini-cli/blob/main/docs/cli/cli-reference.md",
            install_instructions: vec![
                InstallStep {
                    platform: "any",
                    command: "npm install -g @google/gemini-cli",
                },
                InstallStep {
                    platform: "macos",
                    command: "brew install gemini-cli",
                },
            ],
            capabilities: AgentCapabilities {
                preassigned_session_id: false,
                resume: true,
                fork_on_resume: false,
                precise_status: true,
                turn_complete_event: true,
                permission_request_event: true,
            },
        }
    }

    fn build_launch(&self, ctx: &LaunchContext) -> AppResult<LaunchSpec> {
        let mut args: Vec<String> = Vec::new();
        let mut provider_session_id = None;
        match &ctx.mode {
            LaunchMode::Resume(id) => {
                args.push("--resume".into());
                args.push(id.clone());
                provider_session_id = Some(id.clone());
            }
            LaunchMode::Fork(_) => {
                return Err(AppError::Validation(
                    "Gemini CLI has no documented way to copy a session".into(),
                ));
            }
            LaunchMode::New => {}
        }
        let mut env = hook_env(ctx, ProviderId::Gemini);
        let mcp_exe = ctx.memory_mcp.then(|| memory_mcp_executable(ctx)).flatten();
        if ctx.hook.is_some() || mcp_exe.is_some() {
            let current = current_system_settings();
            let base = std::fs::read_to_string(&current).ok();
            match launch_settings(
                base.as_deref(),
                ctx.hook.map(|h| h.relay_executable.as_path()),
                mcp_exe.as_deref().map(|e| (e, ctx.data_dir.as_path())),
            ) {
                Ok(settings) => {
                    let content = serde_json::to_string_pretty(&settings)?;
                    let dir = ctx.data_dir.join("hooks");
                    std::fs::create_dir_all(&dir)?;
                    let digest = content.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
                        (h ^ b as u64).wrapping_mul(0x100_0000_01b3)
                    });
                    let file = dir.join(format!("gemini-settings-{digest:016x}.json"));
                    if std::fs::read_to_string(&file).ok().as_deref() != Some(content.as_str()) {
                        std::fs::write(&file, content)?;
                    }
                    env.push((
                        ENV_SYSTEM_SETTINGS.into(),
                        file.to_string_lossy().into_owned(),
                    ));
                }
                Err(e) => log::warn!(
                    "gemini: no hooks for this session ({e}): {}",
                    current.display()
                ),
            }
        }
        args.extend(ctx.extra_args.iter().cloned());
        if let (LaunchMode::New, Some(p)) = (
            &ctx.mode,
            ctx.initial_prompt.filter(|p| !p.trim().is_empty()),
        ) {
            args.push("--prompt-interactive".into());
            args.push(p.to_string());
        }
        Ok(LaunchSpec {
            program: ctx.executable.clone(),
            args,
            env,
            provider_session_id,
        })
    }

    fn interpret_event(&self, p: &serde_json::Value) -> Option<AgentSignal> {
        let event = str_field(p, "hook_event_name")?.to_string();
        let mut sig = AgentSignal {
            event_name: event.clone(),
            provider_session_id: str_field(p, "session_id").map(str::to_string),
            ..Default::default()
        };
        match event.as_str() {
            "SessionStart" => sig.state = Some(SessionState::Ready),
            "BeforeAgent" => {
                sig.state = Some(SessionState::Working);
                sig.prompt = str_field(p, "prompt").map(str::to_string);
            }
            // A tool finished: the agent is working again (e.g. after an approval).
            "AfterTool" => sig.state = Some(SessionState::Working),
            "Notification" => {
                if str_field(p, "notification_type") == Some("ToolPermission") {
                    sig.state = Some(SessionState::WaitingForInput);
                    sig.message = str_field(p, "message").map(str::to_string);
                    sig.notify = Some(NotifyKind::NeedsInput);
                }
            }
            "AfterAgent" => {
                sig.state = Some(SessionState::Ready);
                sig.message = str_field(p, "prompt_response").map(str::to_string);
                sig.notify = Some(NotifyKind::TurnComplete);
            }
            _ => {}
        }
        Some(sig)
    }

    fn auth_configured(&self) -> Option<bool> {
        if [
            "GEMINI_API_KEY",
            "GOOGLE_API_KEY",
            "GOOGLE_APPLICATION_CREDENTIALS",
        ]
        .iter()
        .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()))
        {
            return Some(true);
        }
        // Presence only (observed location of the cached Google login, never read).
        let home = gemini_home()?;
        if home.join("oauth_creds.json").is_file() || home.join(".env").is_file() {
            return Some(true);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx<'a>(mode: LaunchMode, hook: Option<&'a HookEndpoint>, dir: &Path) -> LaunchContext<'a> {
        LaunchContext {
            session_id: "s",
            executable: PathBuf::from("gemini"),
            cwd: PathBuf::from("."),
            name: "n",
            mode,
            hook,
            data_dir: dir.to_path_buf(),
            extra_args: &[],
            initial_prompt: Some("-fix the tests"),
            capture_usage: false,
            memory_context: None,
            memory_mcp: false,
        }
    }

    #[test]
    fn settings_keep_the_administrators_and_add_hooks_and_mcp() {
        let base = r#"{"security":{"auth":{"enforcedType":"gemini-api-key"}},"hooks":{"AfterAgent":[{"hooks":[{"type":"command","command":"audit"}]}]}}"#;
        let v = launch_settings(
            Some(base),
            Some(Path::new("C:\\Apps\\dcp.exe")),
            Some((Path::new("C:\\Apps\\dcp.exe"), Path::new("D:\\data"))),
        )
        .unwrap();
        assert_eq!(v["security"]["auth"]["enforcedType"], "gemini-api-key");
        let after = v["hooks"]["AfterAgent"].as_array().unwrap();
        assert_eq!(after.len(), 2, "the administrator's hook is kept");
        assert_eq!(after[0]["hooks"][0]["command"], "audit");
        assert_eq!(
            after[1]["hooks"][0]["command"],
            "\"C:/Apps/dcp.exe\" hook-relay"
        );
        for ev in HOOK_EVENTS {
            assert!(v["hooks"][ev].is_array(), "{ev}");
        }
        assert_eq!(
            v["mcpServers"]["devcorepilot-memory"]["args"][0],
            "mcp-memory"
        );
        assert!(launch_settings(Some("// comment\n{}"), Some(Path::new("x")), None).is_err());
        assert!(launch_settings(Some(r#"{"hooks":[]}"#), Some(Path::new("x")), None).is_err());
    }

    #[test]
    fn launch_args() {
        let dir = tempfile::tempdir().unwrap();
        let hook = HookEndpoint {
            relay_executable: PathBuf::from("/x/dcp"),
            port: 1,
            token: "t".into(),
        };
        let spec = GeminiAdapter
            .build_launch(&ctx(LaunchMode::New, Some(&hook), dir.path()))
            .unwrap();
        assert_eq!(spec.args, vec!["--prompt-interactive", "-fix the tests"]);
        assert!(spec.provider_session_id.is_none());
        let file = spec
            .env
            .iter()
            .find(|(k, _)| k == ENV_SYSTEM_SETTINGS)
            .map(|(_, v)| PathBuf::from(v))
            .expect("settings file for this invocation");
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        assert_eq!(
            v["hooks"]["BeforeAgent"][0]["hooks"][0]["command"],
            "\"/x/dcp\" hook-relay"
        );
        let spec = GeminiAdapter
            .build_launch(&ctx(
                LaunchMode::Resume("0b8e1c9a-1111-4222-8333-944445555666".into()),
                Some(&hook),
                dir.path(),
            ))
            .unwrap();
        assert_eq!(
            spec.args,
            vec!["--resume", "0b8e1c9a-1111-4222-8333-944445555666"],
            "no prompt on resume"
        );
        assert!(
            GeminiAdapter
                .build_launch(&ctx(LaunchMode::Fork("x".into()), None, dir.path()))
                .is_err()
        );
        let spec = GeminiAdapter
            .build_launch(&ctx(LaunchMode::New, None, dir.path()))
            .unwrap();
        assert!(spec.env.iter().all(|(k, _)| k != ENV_SYSTEM_SETTINGS));
    }

    #[test]
    fn maps_documented_events() {
        let ev = |name: &str, extra: serde_json::Value| {
            let mut p = json!({"hook_event_name": name, "session_id": "u-1", "cwd": "/w"});
            p.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            GeminiAdapter.interpret_event(&p).unwrap()
        };
        let s = ev("SessionStart", json!({"source": "startup"}));
        assert_eq!(s.state, Some(SessionState::Ready));
        assert_eq!(s.provider_session_id.as_deref(), Some("u-1"));
        let s = ev("BeforeAgent", json!({"prompt": "hello"}));
        assert_eq!(s.state, Some(SessionState::Working));
        assert_eq!(s.prompt.as_deref(), Some("hello"));
        let s = ev(
            "Notification",
            json!({"notification_type": "ToolPermission", "message": "Allow shell?"}),
        );
        assert_eq!(s.state, Some(SessionState::WaitingForInput));
        assert_eq!(s.notify, Some(NotifyKind::NeedsInput));
        let s = ev("Notification", json!({"notification_type": "Other"}));
        assert_eq!(s.state, None);
        let s = ev("AfterAgent", json!({"prompt_response": "done"}));
        assert_eq!(s.state, Some(SessionState::Ready));
        assert_eq!(s.message.as_deref(), Some("done"));
        assert_eq!(s.notify, Some(NotifyKind::TurnComplete));
        assert_eq!(ev("SessionEnd", json!({})).state, None);
        assert!(
            GeminiAdapter
                .interpret_event(&json!({"type": "x"}))
                .is_none()
        );
    }
}
