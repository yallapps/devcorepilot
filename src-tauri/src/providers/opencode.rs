//! OpenCode adapter (B.1), for the OpenCode 1.x line (`npm install -g opencode-ai`, the line that
//! ships Windows packages).
//!
//! Documented mechanisms used (see docs/PROVIDER_CAPABILITIES.md):
//! - `--prompt <text>` first prompt, `--session <id>` resume, `--session <id> --fork` copy,
//! - plugins loaded from the `plugins/` folder of `OPENCODE_CONFIG_DIR` (an extra directory,
//!   loaded after the user's own ones): DevCorePilot ships one small plugin that observes the
//!   documented events (`session.status`, `session.idle`, `session.error`, `permission.updated`,
//!   `permission.replied`, `session.created`) and the `chat.message` hook, and forwards them to the
//!   local hook server. It never answers permissions (`permission.ask` is not used),
//! - `OPENCODE_CONFIG_CONTENT` (inline config, merged) for the memory MCP server.
//!
//! The user's own configuration files are never modified.

use super::*;
use std::path::Path;

pub struct OpenCodeAdapter;

/// Name of the plugin file DevCorePilot writes in its own config directory.
pub const PLUGIN_FILE: &str = "devcorepilot.js";

/// The plugin, written as-is. It is inert without DevCorePilot's environment variables. Event
/// shapes follow the published `@opencode-ai/sdk` types (`properties.sessionID`,
/// `properties.status.type`, `properties.info.parentID`). Sub-agent sessions (with a `parentID`)
/// are ignored so their turns never mark the main session ready.
pub const PLUGIN_SOURCE: &str = r#"// DevCorePilot status plugin — generated, do not edit.
// Observes documented OpenCode events and forwards them to DevCorePilot on this computer.
// It never answers a permission and sends nothing anywhere else.
import net from "node:net";

const PORT = Number(process.env.DEVCOREPILOT_HOOK_PORT || 0);
const TOKEN = process.env.DEVCOREPILOT_HOOK_TOKEN || "";
const SESSION = process.env.DEVCOREPILOT_SESSION_ID || "";

function send(payload) {
  return new Promise((resolve) => {
    const done = () => resolve();
    const s = net.connect({ host: "127.0.0.1", port: PORT }, () => {
      s.end(JSON.stringify({ token: TOKEN, session: SESSION, provider: "opencode", payload }) + "\n");
    });
    s.on("error", done);
    s.on("close", done);
    s.setTimeout(2000, () => s.destroy());
  });
}

export const DevCorePilot = async () => {
  if (!PORT || !TOKEN || !SESSION) return {};
  const children = new Set();
  const main = (sid) => !sid || !children.has(sid);
  return {
    event: async ({ event }) => {
      const p = (event && event.properties) || {};
      switch (event && event.type) {
        case "session.created":
          if (p.info && p.info.parentID) { children.add(p.info.id); return; }
          return send({ opencode_event: "session.created", session_id: p.info && p.info.id });
        case "session.status":
          if (!main(p.sessionID)) return;
          return send({ opencode_event: "session.status", session_id: p.sessionID, status: p.status && p.status.type, message: p.status && p.status.message });
        case "session.idle":
          if (!main(p.sessionID)) return;
          return send({ opencode_event: "session.idle", session_id: p.sessionID });
        case "session.error":
          if (!main(p.sessionID)) return;
          return send({ opencode_event: "session.error", session_id: p.sessionID, error: p.error && (p.error.name || "error") });
        case "permission.updated":
          if (!main(p.sessionID)) return;
          return send({ opencode_event: "permission.updated", session_id: p.sessionID, title: p.title });
        case "permission.replied":
          if (!main(p.sessionID)) return;
          return send({ opencode_event: "permission.replied", session_id: p.sessionID });
      }
    },
    "chat.message": async (input, output) => {
      if (!input || !main(input.sessionID)) return;
      const parts = (output && output.parts) || [];
      const prompt = parts.filter((x) => x && x.type === "text" && typeof x.text === "string").map((x) => x.text).join("\n");
      await send({ opencode_event: "chat.message", session_id: input.sessionID, prompt });
    },
  };
};
"#;

/// Directory given as `OPENCODE_CONFIG_DIR`; holds `plugins/devcorepilot.js`.
pub fn config_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("opencode")
}

pub fn write_plugin(data_dir: &Path) -> std::io::Result<PathBuf> {
    let dir = config_dir(data_dir).join("plugins");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(PLUGIN_FILE);
    if std::fs::read_to_string(&file).ok().as_deref() != Some(PLUGIN_SOURCE) {
        std::fs::write(&file, PLUGIN_SOURCE)?;
    }
    Ok(file)
}

fn user_env_set(key: &str) -> bool {
    std::env::var_os(key).is_some_and(|v| !v.is_empty())
}

impl AgentProvider for OpenCodeAdapter {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ProviderId::OpenCode,
            display_name: "OpenCode",
            executable_name: "opencode",
            docs_url: "https://opencode.ai/v1/docs/cli",
            install_instructions: vec![
                InstallStep {
                    platform: "any",
                    command: "npm install -g opencode-ai",
                },
                InstallStep {
                    platform: "windows",
                    command: "scoop install opencode",
                },
                InstallStep {
                    platform: "macos",
                    command: "brew install anomalyco/tap/opencode",
                },
            ],
            capabilities: AgentCapabilities {
                preassigned_session_id: false,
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
        let mut provider_session_id = None;
        match &ctx.mode {
            LaunchMode::Resume(id) => {
                args.extend(["--session".into(), id.clone()]);
                provider_session_id = Some(id.clone());
            }
            // The copy's id is reported by the plugin (`session.created`).
            LaunchMode::Fork(id) => args.extend(["--session".into(), id.clone(), "--fork".into()]),
            LaunchMode::New => {}
        }
        let mut env = hook_env(ctx, ProviderId::OpenCode);
        // A directory the user set themselves is left alone (statuses are then estimated).
        if ctx.hook.is_some() && !user_env_set("OPENCODE_CONFIG_DIR") {
            write_plugin(&ctx.data_dir)?;
            env.push((
                "OPENCODE_CONFIG_DIR".into(),
                config_dir(&ctx.data_dir).to_string_lossy().into_owned(),
            ));
        }
        if ctx.memory_mcp
            && !user_env_set("OPENCODE_CONFIG_CONTENT")
            && let Some(exe) = memory_mcp_executable(ctx)
        {
            let cfg = serde_json::json!({ "mcp": { crate::mcp::SERVER_NAME: {
                "type": "local",
                "command": [exe.to_string_lossy(), "mcp-memory", "--data-dir", ctx.data_dir.to_string_lossy()],
                "enabled": true
            }}});
            env.push(("OPENCODE_CONFIG_CONTENT".into(), cfg.to_string()));
        }
        args.extend(ctx.extra_args.iter().cloned());
        if let (LaunchMode::New, Some(p)) = (
            &ctx.mode,
            ctx.initial_prompt.filter(|p| !p.trim().is_empty()),
        ) {
            args.push("--prompt".into());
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
        let event = str_field(p, "opencode_event")?.to_string();
        let mut sig = AgentSignal {
            event_name: event.clone(),
            provider_session_id: str_field(p, "session_id").map(str::to_string),
            ..Default::default()
        };
        match event.as_str() {
            "chat.message" => {
                sig.state = Some(SessionState::Working);
                sig.prompt = str_field(p, "prompt").map(str::to_string);
            }
            "session.status" => match str_field(p, "status") {
                Some("busy") => sig.state = Some(SessionState::Working),
                Some("retry") => {
                    sig.state = Some(SessionState::Working);
                    sig.message = str_field(p, "message").map(|m| format!("Retrying: {m}"));
                }
                // `session.idle` follows and carries the turn-complete notification.
                Some("idle") => sig.state = Some(SessionState::Ready),
                _ => {}
            },
            "session.idle" => {
                sig.state = Some(SessionState::Ready);
                sig.notify = Some(NotifyKind::TurnComplete);
            }
            "session.error" => {
                sig.message = str_field(p, "error").map(|e| format!("Error: {e}"));
                sig.notify = Some(NotifyKind::TurnFailed);
            }
            "permission.updated" => {
                sig.state = Some(SessionState::WaitingForInput);
                // The title already says what is asked (e.g. "bash: rm").
                sig.permission = Some(super::PermissionAsk {
                    tool: str_field(p, "title").unwrap_or_default().to_string(),
                    detail: None,
                });
                sig.notify = Some(NotifyKind::NeedsInput);
            }
            "permission.replied" => sig.state = Some(SessionState::Working),
            _ => {}
        }
        Some(sig)
    }

    fn auth_configured(&self) -> Option<bool> {
        // Documented credentials file (presence only, never read).
        let file = home_dir()?
            .join(".local")
            .join("share")
            .join("opencode")
            .join("auth.json");
        file.is_file().then_some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ctx<'a>(mode: LaunchMode, hook: Option<&'a HookEndpoint>, dir: &Path) -> LaunchContext<'a> {
        LaunchContext {
            session_id: "s",
            executable: PathBuf::from("opencode"),
            cwd: PathBuf::from("."),
            name: "n",
            mode,
            hook,
            data_dir: dir.to_path_buf(),
            extra_args: &[],
            initial_prompt: Some("-explain"),
            capture_usage: false,
            memory_context: None,
            memory_mcp: true,
        }
    }

    #[test]
    fn launch_args_plugin_and_mcp() {
        let dir = tempfile::tempdir().unwrap();
        let hook = HookEndpoint {
            relay_executable: PathBuf::from("/x/dcp"),
            port: 1,
            token: "t".into(),
        };
        let spec = OpenCodeAdapter
            .build_launch(&ctx(LaunchMode::New, Some(&hook), dir.path()))
            .unwrap();
        assert_eq!(spec.args, vec!["--prompt", "-explain"]);
        let env = |k: &str| {
            spec.env
                .iter()
                .find(|(a, _)| a == k)
                .map(|(_, v)| v.clone())
        };
        if !user_env_set("OPENCODE_CONFIG_DIR") {
            let cfg = PathBuf::from(env("OPENCODE_CONFIG_DIR").unwrap());
            let plugin = std::fs::read_to_string(cfg.join("plugins").join(PLUGIN_FILE)).unwrap();
            assert_eq!(plugin, PLUGIN_SOURCE);
            assert!(
                !plugin.contains("permission.ask"),
                "never answers permissions"
            );
        }
        if !user_env_set("OPENCODE_CONFIG_CONTENT") {
            let v: serde_json::Value =
                serde_json::from_str(&env("OPENCODE_CONFIG_CONTENT").unwrap()).unwrap();
            assert_eq!(v["mcp"]["devcorepilot-memory"]["type"], "local");
            assert_eq!(v["mcp"]["devcorepilot-memory"]["command"][1], "mcp-memory");
        }
        let spec = OpenCodeAdapter
            .build_launch(&ctx(
                LaunchMode::Resume("ses_1".into()),
                Some(&hook),
                dir.path(),
            ))
            .unwrap();
        assert_eq!(spec.args, vec!["--session", "ses_1"]);
        assert_eq!(spec.provider_session_id.as_deref(), Some("ses_1"));
        let spec = OpenCodeAdapter
            .build_launch(&ctx(LaunchMode::Fork("ses_1".into()), None, dir.path()))
            .unwrap();
        assert_eq!(spec.args, vec!["--session", "ses_1", "--fork"]);
        assert!(spec.provider_session_id.is_none());
        assert!(spec.env.iter().all(|(k, _)| k != "OPENCODE_CONFIG_DIR"));
    }

    /// Runs the real plugin under Node (skipped if Node is absent): it must forward main-session
    /// events to the hook server and drop sub-agent sessions.
    #[test]
    fn plugin_forwards_main_session_events_under_node() {
        let Ok(node) = which::which("node") else {
            eprintln!("node not found: skipped");
            return;
        };
        use std::io::BufRead;
        let dir = tempfile::tempdir().unwrap();
        let plugin = dir.path().join("plugin.mjs");
        std::fs::write(&plugin, PLUGIN_SOURCE).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!(
            "file:///{}",
            plugin
                .to_string_lossy()
                .replace('\\', "/")
                .trim_start_matches('/')
        );
        let script = format!(
            r#"const m = await import({url:?});
const h = await m.DevCorePilot({{}});
await h.event({{ event: {{ type: "session.created", properties: {{ info: {{ id: "ses_main" }} }} }} }});
await h.event({{ event: {{ type: "session.created", properties: {{ info: {{ id: "ses_child", parentID: "ses_main" }} }} }} }});
await h["chat.message"]({{ sessionID: "ses_main" }}, {{ parts: [{{ type: "text", text: "hello" }}, {{ type: "file" }}] }});
await h.event({{ event: {{ type: "session.idle", properties: {{ sessionID: "ses_child" }} }} }});
await h.event({{ event: {{ type: "permission.updated", properties: {{ sessionID: "ses_main", title: "bash" }} }} }});
await h.event({{ event: {{ type: "session.idle", properties: {{ sessionID: "ses_main" }} }} }});
"#
        );
        let child = std::process::Command::new(node)
            .args(["--input-type=module", "-e", &script])
            .env("DEVCOREPILOT_HOOK_PORT", port.to_string())
            .env("DEVCOREPILOT_HOOK_TOKEN", "tok")
            .env("DEVCOREPILOT_SESSION_ID", "dcp-1")
            .spawn()
            .unwrap();
        let mut got = Vec::new();
        for _ in 0..4 {
            let (s, _) = listener.accept().unwrap();
            let mut line = String::new();
            std::io::BufReader::new(s).read_line(&mut line).unwrap();
            let msg: crate::hooks::HookMessage = serde_json::from_str(&line).unwrap();
            assert_eq!(
                (
                    msg.token.as_str(),
                    msg.session.as_str(),
                    msg.provider.as_str()
                ),
                ("tok", "dcp-1", "opencode")
            );
            got.push(OpenCodeAdapter.interpret_event(&msg.payload).unwrap());
        }
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let names: Vec<_> = got.iter().map(|s| s.event_name.as_str()).collect();
        assert_eq!(
            names,
            [
                "session.created",
                "chat.message",
                "permission.updated",
                "session.idle"
            ]
        );
        assert_eq!(got[1].prompt.as_deref(), Some("hello"));
        assert!(
            got.iter()
                .all(|s| s.provider_session_id.as_deref() == Some("ses_main"))
        );
    }

    #[test]
    fn maps_plugin_events() {
        let ev = |v: serde_json::Value| OpenCodeAdapter.interpret_event(&v).unwrap();
        let s = ev(json!({"opencode_event":"chat.message","session_id":"ses_a","prompt":"hi"}));
        assert_eq!(s.state, Some(SessionState::Working));
        assert_eq!(s.prompt.as_deref(), Some("hi"));
        assert_eq!(s.provider_session_id.as_deref(), Some("ses_a"));
        let s = ev(json!({"opencode_event":"session.status","session_id":"ses_a","status":"busy"}));
        assert_eq!(s.state, Some(SessionState::Working));
        let s = ev(json!({"opencode_event":"session.status","session_id":"ses_a","status":"idle"}));
        assert_eq!((s.state, s.notify), (Some(SessionState::Ready), None));
        let s = ev(json!({"opencode_event":"session.idle","session_id":"ses_a"}));
        assert_eq!(s.state, Some(SessionState::Ready));
        assert_eq!(s.notify, Some(NotifyKind::TurnComplete));
        let s = ev(
            json!({"opencode_event":"permission.updated","session_id":"ses_a","title":"bash: rm"}),
        );
        assert_eq!(s.state, Some(SessionState::WaitingForInput));
        assert_eq!(
            s.permission.as_ref().map(|a| a.tool.as_str()),
            Some("bash: rm")
        );
        assert_eq!(s.notify, Some(NotifyKind::NeedsInput));
        let s =
            ev(json!({"opencode_event":"session.error","session_id":"ses_a","error":"ApiError"}));
        assert_eq!(s.notify, Some(NotifyKind::TurnFailed));
        assert!(
            OpenCodeAdapter
                .interpret_event(&json!({"hook_event_name":"Stop"}))
                .is_none()
        );
    }
}
