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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookMessage {
    pub token: String,
    pub session: String,
    pub provider: String,
    pub payload: serde_json::Value,
}

pub type HookHandler = Arc<dyn Fn(HookMessage) + Send + Sync>;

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
        let expected = token.clone();
        std::thread::Builder::new()
            .name("hook-server".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let handler = handler.clone();
                    let expected = expected.clone();
                    std::thread::spawn(move || {
                        if let Some(msg) = read_message(stream) {
                            if constant_time_eq(msg.token.as_bytes(), expected.as_bytes()) {
                                handler(msg);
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
pub fn run_relay(args: &[String]) -> i32 {
    // Codex notify passes the payload as the last argument; Claude hooks pass it on stdin.
    let payload = match args.iter().rev().find(|a| a.trim_start().starts_with('{')) {
        Some(arg) => serde_json::from_str(arg).ok(),
        None => read_stdin().and_then(|b| serde_json::from_slice(&b).ok()),
    };
    if let Some(p) = payload {
        let _ = forward(p, Duration::from_millis(800));
    }
    0
}

fn read_stdin() -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    std::io::stdin()
        .take(MAX_PAYLOAD)
        .read_to_end(&mut buf)
        .ok()?;
    Some(buf)
}

/// Send one payload to the hook server named by the environment of the agent process.
fn forward(payload: serde_json::Value, connect_timeout: Duration) -> Option<()> {
    let port: u16 = std::env::var(ENV_PORT).ok()?.parse().ok()?;
    let msg = HookMessage {
        token: std::env::var(ENV_TOKEN).ok()?,
        session: std::env::var(ENV_SESSION).ok()?,
        provider: std::env::var(ENV_PROVIDER).unwrap_or_default(),
        payload,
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
    stream.flush().ok()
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
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn server_accepts_valid_token_and_rejects_others() {
        let (tx, rx) = mpsc::channel();
        let tx = parking_lot::Mutex::new(tx);
        let server = HookServer::start(Arc::new(move |m: HookMessage| {
            let _ = tx.lock().send(m.session);
        }))
        .unwrap();
        let send = |token: &str, session: &str| {
            let mut s = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
            let m = HookMessage {
                token: token.into(),
                session: session.into(),
                provider: "codex".into(),
                payload: serde_json::json!({}),
            };
            s.write_all((serde_json::to_string(&m).unwrap() + "\n").as_bytes())
                .unwrap();
        };
        send("wrong", "bad");
        send(&server.token, "good");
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
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
