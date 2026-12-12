//! OpenAI Codex CLI adapter.
//!
//! Documented mechanisms used:
//! - `codex resume <SESSION_ID>`,
//! - `-c key=value` config overrides (value parsed as TOML),
//! - `notify` program receiving an `agent-turn-complete` JSON payload as its last argument,
//! - lifecycle hooks payloads (if the user trusted DevCorePilot hooks; opt-in, never silent).
//!
//! Observed-only (best effort, see TD-008): rollout files `sessions/YYYY/MM/DD/rollout-*.jsonl`
//! whose first line is a `session_meta` record with `id` and `cwd`.

use super::*;
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::SystemTime;

pub struct CodexAdapter;

/// MCP server name for the memory server (TOML bare key: no dash).
pub const MCP_NAME: &str = "devcorepilot_memory";

fn toml_string(s: &str) -> String {
    if !s.contains('\'') && !s.contains('\n') {
        format!("'{s}'")
    } else {
        format!(
            "\"{}\"",
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
        )
    }
}

pub fn notify_override(relay: &Path) -> String {
    format!(
        "notify=[{}, 'hook-relay']",
        toml_string(&relay.to_string_lossy())
    )
}

impl AgentProvider for CodexAdapter {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ProviderId::Codex,
            display_name: "Codex",
            executable_name: "codex",
            docs_url: "https://learn.chatgpt.com/docs/cli",
            install_instructions: vec![
                InstallStep {
                    platform: "any",
                    command: "npm install -g @openai/codex",
                },
                InstallStep {
                    platform: "macos",
                    command: "brew install --cask codex",
                },
            ],
            capabilities: AgentCapabilities {
                preassigned_session_id: false,
                resume: true,
                fork_on_resume: true,
                precise_status: false,
                turn_complete_event: true,
                permission_request_event: false,
            },
        }
    }

    fn build_launch(&self, ctx: &LaunchContext) -> AppResult<LaunchSpec> {
        let mut args: Vec<String> = Vec::new();
        let mut provider_session_id = None;
        match &ctx.mode {
            LaunchMode::Resume(id) => {
                args.push("resume".into());
                args.push(id.clone());
                provider_session_id = Some(id.clone());
            }
            // Documented `codex fork <id>`: the copy's id is discovered like a new session's.
            LaunchMode::Fork(id) => {
                args.push("fork".into());
                args.push(id.clone());
            }
            LaunchMode::New => {}
        }
        if let Some(h) = ctx.hook {
            args.push("-c".into());
            args.push(notify_override(&h.relay_executable));
        }
        if ctx.memory_mcp
            && let Some(exe) = memory_mcp_executable(ctx)
        {
            // Documented `mcp_servers.<name>.command/args` config, for this invocation only.
            args.push("-c".into());
            args.push(format!(
                "mcp_servers.{MCP_NAME}.command={}",
                toml_string(&exe.to_string_lossy())
            ));
            args.push("-c".into());
            args.push(format!(
                "mcp_servers.{MCP_NAME}.args=['mcp-memory', '--data-dir', {}]",
                toml_string(&ctx.data_dir.to_string_lossy())
            ));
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
            env: hook_env(ctx, ProviderId::Codex),
            provider_session_id,
        })
    }

    fn interpret_event(&self, p: &serde_json::Value) -> Option<AgentSignal> {
        // `notify` payload (documented): { "type": "agent-turn-complete", "thread-id", "turn-id", "cwd", "last-assistant-message" }
        if let Some(kind) = str_field(p, "type") {
            let mut sig = AgentSignal {
                event_name: kind.to_string(),
                provider_session_id: str_field(p, "thread-id").map(str::to_string),
                ..Default::default()
            };
            if kind == "agent-turn-complete" {
                sig.state = Some(SessionState::Ready);
                sig.message = str_field(p, "last-assistant-message").map(str::to_string);
                sig.notify = Some(NotifyKind::TurnComplete);
            }
            return Some(sig);
        }
        // Lifecycle hooks payload (documented; only present if the user trusted the hooks).
        let event = str_field(p, "hook_event_name")?.to_string();
        let mut sig = AgentSignal {
            event_name: event.clone(),
            provider_session_id: str_field(p, "session_id").map(str::to_string),
            ..Default::default()
        };
        match event.as_str() {
            "SessionStart" => sig.state = Some(SessionState::Ready),
            "UserPromptSubmit" => {
                sig.state = Some(SessionState::Working);
                sig.prompt = str_field(p, "prompt").map(str::to_string);
            }
            "PostToolUse" => {
                sig.state = Some(SessionState::Working);
                sig.tool = super::permission_ask(p);
            }
            "PermissionRequest" => {
                sig.state = Some(SessionState::WaitingForInput);
                sig.permission = super::permission_ask(p);
                sig.notify = Some(NotifyKind::NeedsInput);
            }
            "Stop" => {
                // The turn-complete notification comes from `notify` (always injected); notifying
                // here too would announce every turn twice.
                sig.state = Some(SessionState::Ready);
                sig.message = str_field(p, "last_assistant_message").map(str::to_string);
            }
            _ => {}
        }
        Some(sig)
    }

    /// Observed on codex-cli 0.159: `notify` also fires `agent-turn-complete` for ephemeral
    /// auxiliary threads (e.g. automatic thread-title generation) that have no rollout file.
    /// Such signals must not mark the session Ready nor replace its resumable id.
    fn belongs_to_session(&self, sig: &AgentSignal, known: Option<&str>, cwd: &Path) -> bool {
        let Some(thread) = sig.provider_session_id.as_deref() else {
            return true;
        };
        match known {
            Some(k) => k == thread,
            None => codex_home()
                .map(|h| rollout_exists(&h.join("sessions"), thread, cwd))
                .unwrap_or(false),
        }
    }

    fn auth_configured(&self) -> Option<bool> {
        if std::env::var_os("OPENAI_API_KEY").is_some() {
            return Some(true);
        }
        let home = codex_home()?;
        if home.join("auth.json").is_file() {
            return Some(true);
        }
        None
    }
}

pub fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join(".codex")))
}

fn normalize_path(p: &str) -> String {
    let s = p.replace('\\', "/");
    let s = s.trim_end_matches('/');
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s.to_string()
    }
}

/// Read the `session_meta` record (first line) of a rollout file. Observed format, not a contract.
pub fn read_rollout_meta(path: &Path) -> Option<(String, String)> {
    let f = std::fs::File::open(path).ok()?;
    let mut line = String::new();
    BufReader::new(f).take_line(&mut line, 4 * 1024 * 1024)?;
    let v: serde_json::Value = serde_json::from_str(&line).ok()?;
    if v.get("type")?.as_str()? != "session_meta" {
        return None;
    }
    let payload = v.get("payload")?;
    let id = payload
        .get("id")
        .or_else(|| payload.get("session_id"))?
        .as_str()?
        .to_string();
    let cwd = payload.get("cwd")?.as_str()?.to_string();
    Some((id, cwd))
}

trait TakeLine {
    fn take_line(self, buf: &mut String, max: u64) -> Option<()>;
}
impl<R: std::io::Read> TakeLine for BufReader<R> {
    fn take_line(self, buf: &mut String, max: u64) -> Option<()> {
        use std::io::Read;
        let mut limited = BufReader::new(self.take(max));
        limited.read_line(buf).ok().filter(|n| *n > 0).map(|_| ())
    }
}

/// Best-effort discovery of the Codex session id of a freshly launched interactive session:
/// newest rollout created after `since` whose cwd matches and that no other session owns.
pub fn find_new_rollout(
    sessions_root: &Path,
    cwd: &Path,
    since: SystemTime,
    exclude: &HashSet<String>,
) -> Option<String> {
    let want = normalize_path(&cwd.to_string_lossy());
    let mut candidates: Vec<(SystemTime, PathBuf)> = Vec::new();
    collect_recent(sessions_root, since, 0, &mut candidates);
    candidates.sort_by_key(|c| std::cmp::Reverse(c.0));
    for (_, path) in candidates {
        if let Some((id, rcwd)) = read_rollout_meta(&path)
            && normalize_path(&rcwd) == want
            && !exclude.contains(&id)
        {
            return Some(id);
        }
    }
    None
}

/// Whether a persisted rollout exists for `thread_id` with the given cwd (recent days only).
pub fn rollout_exists(sessions_root: &Path, thread_id: &str, cwd: &Path) -> bool {
    let want = normalize_path(&cwd.to_string_lossy());
    let mut files = Vec::new();
    collect_recent(sessions_root, SystemTime::UNIX_EPOCH, 0, &mut files);
    files.iter().any(|(_, p)| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().contains(thread_id))
            && read_rollout_meta(p)
                .is_some_and(|(id, c)| id == thread_id && normalize_path(&c) == want)
    })
}

fn collect_recent(
    dir: &Path,
    since: SystemTime,
    depth: usize,
    out: &mut Vec<(SystemTime, PathBuf)>,
) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    // Only the most recent year/month/day directories are relevant.
    entries.sort_by_key(|e| std::cmp::Reverse(e.file_name()));
    for e in entries
        .into_iter()
        .take(if depth < 3 { 2 } else { usize::MAX })
    {
        let p = e.path();
        let Ok(md) = e.metadata() else { continue };
        if md.is_dir() && depth < 3 {
            collect_recent(&p, since, depth + 1, out);
        } else if md.is_file()
            && p.extension().is_some_and(|x| x == "jsonl")
            && p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("rollout-"))
        {
            let t = md
                .created()
                .or_else(|_| md.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            if t >= since {
                out.push((t, p));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn notify_override_is_valid_toml_literal() {
        assert_eq!(
            notify_override(Path::new("C:\\Apps\\dcp.exe")),
            "notify=['C:\\Apps\\dcp.exe', 'hook-relay']"
        );
        assert_eq!(
            notify_override(Path::new("/opt/it's/dcp")),
            "notify=[\"/opt/it's/dcp\", 'hook-relay']"
        );
    }

    #[test]
    fn memory_mcp_server_is_passed_as_documented_config() {
        let dir = tempfile::tempdir().unwrap();
        let hook = HookEndpoint {
            relay_executable: PathBuf::from("C:\\Apps\\dcp.exe"),
            port: 1,
            token: "t".into(),
        };
        let c = LaunchContext {
            session_id: "s",
            executable: PathBuf::from("codex"),
            cwd: PathBuf::from("."),
            name: "n",
            mode: LaunchMode::New,
            hook: Some(&hook),
            data_dir: dir.path().to_path_buf(),
            extra_args: &[],
            initial_prompt: None,
            capture_usage: false,
            memory_context: None,
            memory_mcp: true,
        };
        let spec = CodexAdapter.build_launch(&c).unwrap();
        assert!(
            spec.args
                .iter()
                .any(|a| a == "mcp_servers.devcorepilot_memory.command='C:\\Apps\\dcp.exe'")
        );
        assert!(spec.args.iter().any(|a| {
            a.starts_with("mcp_servers.devcorepilot_memory.args=['mcp-memory', '--data-dir', '")
        }));
    }

    #[test]
    fn resume_and_new_args() {
        let dir = tempfile::tempdir().unwrap();
        let hook = HookEndpoint {
            relay_executable: PathBuf::from("/x/dcp"),
            port: 1,
            token: "t".into(),
        };
        let mk = |mode| LaunchContext {
            session_id: "s",
            executable: PathBuf::from("codex"),
            cwd: PathBuf::from("."),
            name: "n",
            mode,
            hook: Some(&hook),
            data_dir: dir.path().to_path_buf(),
            extra_args: &[],
            initial_prompt: None,
            capture_usage: false,
            memory_context: None,
            memory_mcp: false,
        };
        let spec = CodexAdapter.build_launch(&mk(LaunchMode::New)).unwrap();
        assert_eq!(spec.args, vec!["-c", "notify=['/x/dcp', 'hook-relay']"]);
        assert!(spec.provider_session_id.is_none());
        let spec = CodexAdapter
            .build_launch(&mk(LaunchMode::Resume("019a".into())))
            .unwrap();
        assert_eq!(&spec.args[..2], &["resume", "019a"]);
        let spec = CodexAdapter
            .build_launch(&mk(LaunchMode::Fork("019b".into())))
            .unwrap();
        assert_eq!(&spec.args[..2], &["fork", "019b"]);
        assert!(
            spec.provider_session_id.is_none(),
            "the copy's id is discovered later"
        );
    }

    #[test]
    fn maps_notify_payload() {
        let s = CodexAdapter
            .interpret_event(&json!({"type":"agent-turn-complete","thread-id":"t1","turn-id":"u","last-assistant-message":"ok"}))
            .unwrap();
        assert_eq!(s.state, Some(SessionState::Ready));
        assert_eq!(s.provider_session_id.as_deref(), Some("t1"));
        assert_eq!(s.notify, Some(NotifyKind::TurnComplete));
    }

    #[test]
    fn finds_rollout_by_cwd() {
        let dir = tempfile::tempdir().unwrap();
        let day = dir.path().join("2026/11/28");
        std::fs::create_dir_all(&day).unwrap();
        let since = SystemTime::now() - std::time::Duration::from_secs(5);
        let line = |id: &str, cwd: &str| {
            json!({"type":"session_meta","payload":{"id":id,"cwd":cwd}}).to_string() + "\n{}\n"
        };
        std::fs::write(
            day.join("rollout-2026-11-28T10-00-00-id-other.jsonl"),
            line("id-other", "/work/other"),
        )
        .unwrap();
        std::fs::write(
            day.join("rollout-2026-11-28T10-00-01-id-mine.jsonl"),
            line("id-mine", "/work/proj"),
        )
        .unwrap();
        let found = find_new_rollout(dir.path(), Path::new("/work/proj/"), since, &HashSet::new());
        assert_eq!(found.as_deref(), Some("id-mine"));
        let ex: HashSet<String> = ["id-mine".to_string()].into();
        assert!(find_new_rollout(dir.path(), Path::new("/work/proj"), since, &ex).is_none());
        assert!(rollout_exists(
            dir.path(),
            "id-mine",
            Path::new("/work/proj")
        ));
        assert!(!rollout_exists(
            dir.path(),
            "id-mine",
            Path::new("/work/other")
        ));
        assert!(!rollout_exists(
            dir.path(),
            "ephemeral-title-thread",
            Path::new("/work/proj")
        ));
    }

    #[test]
    fn auxiliary_threads_are_not_the_session() {
        let sig = |t: &str| AgentSignal {
            event_name: "agent-turn-complete".into(),
            provider_session_id: Some(t.into()),
            ..Default::default()
        };
        assert!(CodexAdapter.belongs_to_session(&sig("main"), Some("main"), Path::new("/x")));
        assert!(!CodexAdapter.belongs_to_session(
            &sig("title-thread"),
            Some("main"),
            Path::new("/x")
        ));
    }
}
