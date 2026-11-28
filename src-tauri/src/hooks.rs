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
    let _ = relay(args);
    0
}

fn relay(args: &[String]) -> Option<()> {
    let port: u16 = std::env::var(ENV_PORT).ok()?.parse().ok()?;
    let token = std::env::var(ENV_TOKEN).ok()?;
    let session = std::env::var(ENV_SESSION).ok()?;
    let provider = std::env::var(ENV_PROVIDER).unwrap_or_default();
    // Codex notify passes the payload as the last argument; Claude hooks pass it on stdin.
    let payload: serde_json::Value =
        match args.iter().rev().find(|a| a.trim_start().starts_with('{')) {
            Some(arg) => serde_json::from_str(arg).ok()?,
            None => {
                let mut buf = String::new();
                std::io::stdin()
                    .take(MAX_PAYLOAD)
                    .read_to_string(&mut buf)
                    .ok()?;
                serde_json::from_str(&buf).ok()?
            }
        };
    let msg = HookMessage {
        token,
        session,
        provider,
        payload,
    };
    let mut stream = TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        Duration::from_millis(800),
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
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
