//! Loopback channel between agent hooks and the app (TD-005).
//!
//! The agent runs `devcorepilot hook-relay`; the relay reads routing info from env vars set by
//! DevCorePilot at launch, reads the event JSON (stdin for Claude hooks, last argv for Codex
//! notify), forwards one line to `127.0.0.1:<port>` and exits. It never prints to stdout
//! (Claude interprets hook stdout) and always exits 0 so it can never block an agent.

use crate::providers::{ENV_PORT, ENV_PROVIDER, ENV_SESSION, ENV_TOKEN};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

const MAX_PAYLOAD: u64 = 1024 * 1024;
/// What the relay reads from an agent on stdin (a hook payload can carry a whole written file);
/// it forwards only what DevCorePilot uses, well under [`MAX_PAYLOAD`].
const MAX_STDIN: u64 = 64 * 1024 * 1024;
/// `tool_input` fields kept for the session view (what a permission request is about).
const TOOL_INPUT_KEPT: &[&str] = &[
    "command",
    "file_path",
    "notebook_path",
    "path",
    "url",
    "query",
    "pattern",
    "description",
];
const TOOL_INPUT_MAX_CHARS: usize = 2_000;
const TEXT_MAX_CHARS: usize = 200_000;
/// Hook connections handled at the same time; extra ones are closed (agents send one short line).
const MAX_CONNECTIONS: usize = 64;

/// Token given to the processes of one session (B.7): HMAC-SHA256 of the session id keyed by the
/// server's secret. A process only knows its own session's token, so it cannot report events
/// (or take queued prompts) for another session; the server secret never leaves DevCorePilot.
pub fn session_token(server_secret: &str, session: &str) -> String {
    use hmac::{Hmac, Mac};
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(server_secret.as_bytes())
        .expect("HMAC accepts any key length");
    mac.update(session.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookMessage {
    pub token: String,
    pub session: String,
    pub provider: String,
    pub payload: serde_json::Value,
    /// The relay waits for one reply line (Claude `Stop`: turn-end delivery, TD-023).
    #[serde(default)]
    pub want_reply: bool,
}

/// What a hook handler answers: the text sent back when the relay asked for a reply, and what to
/// do once it was written. `then` gets `true` only when the reply went out while the relay was
/// still waiting for it.
pub struct HookAnswer {
    pub reply: Option<String>,
    pub then: Option<Box<dyn FnOnce(bool) + Send>>,
}

impl From<Option<String>> for HookAnswer {
    fn from(reply: Option<String>) -> Self {
        Self { reply, then: None }
    }
}

/// Handles a hook message (see [`HookAnswer`]).
pub type HookHandler = Arc<dyn Fn(HookMessage) -> HookAnswer + Send + Sync>;

/// How long the relay waits for a turn-end reply before letting the agent stop normally.
pub const REPLY_TIMEOUT: Duration = Duration::from_secs(4);
/// A turn-end reply found later than this is not sent (and not recorded as delivered): the relay,
/// waiting at most [`REPLY_TIMEOUT`], might no longer be there to receive it.
pub const REPLY_DEADLINE: Duration = Duration::from_millis(2500);

pub struct HookServer {
    pub port: u16,
    pub token: String,
}

impl HookServer {
    pub fn start(handler: HookHandler) -> std::io::Result<Self> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
        let port = listener.local_addr()?.port();
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let secret = token.clone();
        let active = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        std::thread::Builder::new()
            .name("hook-server".into())
            .spawn(move || {
                use std::sync::atomic::Ordering;
                for stream in listener.incoming().flatten() {
                    if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                        active.fetch_sub(1, Ordering::SeqCst);
                        log::warn!("hook connection refused: too many at once");
                        continue;
                    }
                    let handler = handler.clone();
                    let secret = secret.clone();
                    let active = active.clone();
                    std::thread::spawn(move || {
                        struct Release(Arc<std::sync::atomic::AtomicUsize>);
                        impl Drop for Release {
                            fn drop(&mut self) {
                                self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                            }
                        }
                        let _release = Release(active);
                        let Ok(mut writer) = stream.try_clone() else {
                            return;
                        };
                        if let Some(msg) = read_message(stream) {
                            let expected = session_token(&secret, &msg.session);
                            if constant_time_eq(msg.token.as_bytes(), expected.as_bytes()) {
                                let received = std::time::Instant::now();
                                let want = msg.want_reply;
                                let HookAnswer { mut reply, then } = handler(msg);
                                let mut delivered = false;
                                if want {
                                    // Too late (a second of margin under the relay's own wait):
                                    // not sent at all, so what is sent and what is recorded agree.
                                    if received.elapsed() + Duration::from_secs(1) >= REPLY_TIMEOUT
                                    {
                                        reply = None;
                                    }
                                    let line =
                                        serde_json::json!({ "block": reply }).to_string() + "\n";
                                    delivered = writer.write_all(line.as_bytes()).is_ok()
                                        && reply.is_some();
                                }
                                if let Some(then) = then {
                                    then(delivered);
                                }
                            } else {
                                log::warn!("hook message rejected: bad token");
                            }
                        }
                    });
                }
            })?;
        Ok(Self { port, token })
    }
}

fn read_message(stream: TcpStream) -> Option<HookMessage> {
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    let mut line = String::new();
    BufReader::new(stream.take(MAX_PAYLOAD))
        .read_line(&mut line)
        .ok()?;
    serde_json::from_str(&line).ok()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Entry point of `devcorepilot hook-relay [json]`. Always returns exit code 0.
///
/// For a Claude Code `Stop` event the relay waits briefly for a reply: when DevCorePilot has a
/// prompt to deliver at turn end, it prints the documented Stop hook output
/// `{"hookSpecificOutput":{"hookEventName":"Stop","additionalContext":…}}` (non-error feedback the
/// conversation continues with — verified live; shown as "Ran 1 stop hook") — no keystroke involved
/// (TD-023). Any other event, a timeout or an error prints nothing.
pub fn run_relay(args: &[String]) -> i32 {
    // Codex notify passes the payload as the last argument; Claude hooks pass it on stdin.
    let payload: Option<serde_json::Value> =
        match args.iter().rev().find(|a| a.trim_start().starts_with('{')) {
            Some(arg) => serde_json::from_str(arg).ok(),
            None => read_stdin().and_then(|b| serde_json::from_slice(&b).ok()),
        };
    let Some(mut payload) = payload else { return 0 };
    slim(&mut payload);
    let provider = std::env::var(ENV_PROVIDER).unwrap_or_default();
    let want_reply = matches!(provider.as_str(), "claude-code" | "codex")
        && payload.get("hook_event_name").and_then(|v| v.as_str()) == Some("Stop");
    if let Some(reason) = forward(payload, Duration::from_millis(800), want_reply) {
        let mut stdout = std::io::stdout();
        let _ = writeln!(stdout, "{}", stop_output(&provider, &reason));
        let _ = stdout.flush();
    }
    0
}

/// Documented Stop hook output that makes the agent continue with `text` (TD-023, TD-025):
/// Claude Code takes `additionalContext`; Codex creates a continuation prompt from
/// `decision: "block"` + `reason`.
pub fn stop_output(provider: &str, text: &str) -> serde_json::Value {
    if provider == "codex" {
        serde_json::json!({ "decision": "block", "reason": text })
    } else {
        serde_json::json!({ "hookSpecificOutput": { "hookEventName": "Stop", "additionalContext": text } })
    }
}

fn cut(s: &mut String, max: usize) {
    if let Some((i, _)) = s.char_indices().nth(max) {
        s.truncate(i);
    }
}

/// Keeps only what DevCorePilot reads from a hook payload: tool results and file contents are
/// dropped, long texts shortened, so a large edit never loses its event (server line limit) and
/// less of the user's content travels to the manager.
fn slim(p: &mut serde_json::Value) {
    let Some(obj) = p.as_object_mut() else { return };
    obj.remove("tool_response");
    if let Some(input) = obj.get_mut("tool_input").and_then(|v| v.as_object_mut()) {
        input.retain(|k, v| TOOL_INPUT_KEPT.contains(&k.as_str()) && v.is_string());
        for v in input.values_mut() {
            if let serde_json::Value::String(s) = v {
                cut(s, TOOL_INPUT_MAX_CHARS);
            }
        }
    }
    for k in ["prompt", "last_assistant_message", "message"] {
        if let Some(serde_json::Value::String(s)) = obj.get_mut(k) {
            cut(s, TEXT_MAX_CHARS);
        }
    }
}

fn read_stdin() -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    std::io::stdin()
        .take(MAX_STDIN)
        .read_to_end(&mut buf)
        .ok()?;
    Some(buf)
}

/// Send one payload to the hook server named by the environment of the agent process. With
/// `want_reply`, wait for the server's reply line and return the text to deliver, if any.
fn forward(
    payload: serde_json::Value,
    connect_timeout: Duration,
    want_reply: bool,
) -> Option<String> {
    let port: u16 = std::env::var(ENV_PORT).ok()?.parse().ok()?;
    let msg = HookMessage {
        token: std::env::var(ENV_TOKEN).ok()?,
        session: std::env::var(ENV_SESSION).ok()?,
        provider: std::env::var(ENV_PROVIDER).unwrap_or_default(),
        payload,
        want_reply,
    };
    let mut stream = TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        connect_timeout,
    )
    .ok()?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .ok()?;
    let mut line = serde_json::to_string(&msg).ok()?;
    line.push('\n');
    stream.write_all(line.as_bytes()).ok()?;
    stream.flush().ok()?;
    if !want_reply {
        return None;
    }
    stream.set_read_timeout(Some(REPLY_TIMEOUT)).ok()?;
    let mut reply = String::new();
    BufReader::new(stream.take(MAX_PAYLOAD))
        .read_line(&mut reply)
        .ok()?;
    let v: serde_json::Value = serde_json::from_str(&reply).ok()?;
    v.get("block")?
        .as_str()
        .map(String::from)
        .filter(|s| !s.trim().is_empty())
}

// ───────────── status line relay (Lot A.3) ─────────────

/// Marker wrapping status line JSON so the manager routes it to usage, not to status.
pub const STATUSLINE_KIND: &str = "statusline";
/// The user's own status line command, chained so DevCorePilot never replaces it.
pub const ENV_USER_STATUSLINE: &str = "DEVCOREPILOT_USER_STATUSLINE";

/// Entry point of `devcorepilot status-relay`, configured as Claude Code's status line for
/// sessions launched by DevCorePilot. Forwards the documented JSON to DevCorePilot, then prints
/// the user's own status line (if any) or a compact default. Always exits 0.
pub fn run_status_relay(_args: &[String]) -> i32 {
    let input = read_stdin().unwrap_or_default();
    let parsed: Option<serde_json::Value> = serde_json::from_slice(&input).ok();
    if let Some(v) = &parsed {
        let _ = forward(
            serde_json::json!({ "devcorepilot": STATUSLINE_KIND, "data": v }),
            Duration::from_millis(300),
            false,
        );
    }
    let out = match std::env::var(ENV_USER_STATUSLINE)
        .ok()
        .filter(|c| !c.trim().is_empty())
    {
        Some(cmd) => run_user_statusline(&cmd, &input).unwrap_or_default(),
        None => parsed
            .map(|v| crate::usage::default_line(&crate::usage::parse_statusline(&v)) + "\n")
            .unwrap_or_default()
            .into_bytes(),
    };
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(&out);
    let _ = stdout.flush();
    0
}

/// Run the user's status line command with the same stdin, as Claude Code would (in a shell),
/// with a timeout so a slow script can never stall the relay.
pub fn run_user_statusline(cmd: &str, input: &[u8]) -> Option<Vec<u8>> {
    use std::process::Stdio;
    let mut c = shell_command(cmd);
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = c.spawn().ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let data = input.to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&data);
        });
    }
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = (&mut stdout).take(256 * 1024).read_to_end(&mut out);
        out
    });
    let end = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    reader.join().ok()
}

/// Shell used for the user's status line command. Unix: `sh -c`. Windows: Git Bash when it can
/// be found (Claude Code's own shell on Windows, `CLAUDE_CODE_GIT_BASH_PATH` first), else `cmd /C`.
fn shell_command(cmd: &str) -> std::process::Command {
    if !cfg!(windows) {
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(cmd);
        return c;
    }
    let git_bash = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| {
            let git = which::which("git").ok()?;
            // <Git>\cmd\git.exe or <Git>\bin\git.exe → <Git>\bin\bash.exe
            let root = git.parent()?.parent()?;
            Some(root.join("bin").join("bash.exe")).filter(|p| p.is_file())
        });
    match git_bash {
        Some(bash) => {
            let mut c = std::process::Command::new(bash);
            c.arg("-c").arg(cmd);
            c
        }
        None => {
            let mut c = std::process::Command::new("cmd");
            c.arg("/C").arg(cmd);
            c
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn relay_forwards_only_what_is_used_from_tool_payloads() {
        let mut p = serde_json::json!({
            "hook_event_name": "PermissionRequest",
            "tool_name": "Write",
            "tool_input": {"file_path": "a.txt", "content": "x".repeat(3_000_000), "n": 3},
            "tool_response": {"big": "y".repeat(10)},
            "prompt": "z".repeat(TEXT_MAX_CHARS + 5),
        });
        super::slim(&mut p);
        assert_eq!(p["tool_input"], serde_json::json!({"file_path": "a.txt"}));
        assert!(p.get("tool_response").is_none());
        assert_eq!(
            p["prompt"].as_str().unwrap().chars().count(),
            TEXT_MAX_CHARS
        );
        assert!(serde_json::to_string(&p).unwrap().len() < MAX_PAYLOAD as usize);
    }

    use super::*;
    use std::sync::mpsc;

    #[test]
    fn stop_output_uses_each_provider_documented_format() {
        let c = stop_output("codex", "next");
        assert_eq!(
            c,
            serde_json::json!({ "decision": "block", "reason": "next" })
        );
        let a = stop_output("claude-code", "next");
        assert_eq!(a["hookSpecificOutput"]["additionalContext"], "next");
        assert_eq!(a["hookSpecificOutput"]["hookEventName"], "Stop");
    }

    #[test]
    fn server_accepts_valid_token_and_rejects_others() {
        let (tx, rx) = mpsc::channel();
        let tx = parking_lot::Mutex::new(tx);
        let server = HookServer::start(Arc::new(move |m: HookMessage| {
            let _ = tx.lock().send(m.session);
            None.into()
        }))
        .unwrap();
        let send = |token: &str, session: &str| {
            let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
            let m = HookMessage {
                token: token.into(),
                session: session.into(),
                provider: "codex".into(),
                payload: serde_json::json!({}),
                want_reply: false,
            };
            s.write_all((serde_json::to_string(&m).unwrap() + "\n").as_bytes())
                .unwrap();
        };
        send("wrong", "bad");
        // The server secret itself is not a session token.
        send(&server.token, "good");
        // Session A's token cannot speak for session B.
        send(&session_token(&server.token, "a"), "b");
        send(&session_token(&server.token, "good"), "good");
        let got = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(got, "good");
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn user_statusline_command_is_chained_with_stdin() {
        let cmd = if cfg!(windows) { "findstr x" } else { "grep x" };
        let out = run_user_statusline(cmd, b"a\nxyz\n").unwrap();
        assert_eq!(String::from_utf8_lossy(&out).trim(), "xyz");
    }

    #[test]
    fn server_replies_when_the_relay_waits_for_turn_end_delivery() {
        let server = HookServer::start(Arc::new(|m: HookMessage| {
            (m.payload["hook_event_name"] == "Stop")
                .then(|| "next prompt".to_string())
                .into()
        }))
        .unwrap();
        let ask = |event: &str| {
            let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
            let m = HookMessage {
                token: session_token(&server.token, "s"),
                session: "s".into(),
                provider: "claude-code".into(),
                payload: serde_json::json!({ "hook_event_name": event }),
                want_reply: true,
            };
            s.write_all((serde_json::to_string(&m).unwrap() + "\n").as_bytes())
                .unwrap();
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut line = String::new();
            BufReader::new(s).read_line(&mut line).unwrap();
            serde_json::from_str::<serde_json::Value>(&line).unwrap()
        };
        assert_eq!(ask("Stop")["block"], "next prompt");
        assert!(ask("Notification")["block"].is_null());
    }

    #[test]
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
