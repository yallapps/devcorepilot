//! Wire protocol between the UI and the detached host.
//!
//! Frame = `[kind: u8][len: u32 LE][payload]`. Control messages are JSON; terminal input and
//! output are raw bytes (no base64). The first client frame must be `HELLO` with the token
//! read from the endpoint file, otherwise the host closes the connection.

use super::{BackendEvent, LiveSession, SpawnSpec};
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

/// Bumped on any incompatible change. A host with another version is replaced when idle.
pub const PROTOCOL_VERSION: u32 = 2;
pub const MAX_FRAME: usize = 16 * 1024 * 1024;

// client → host
pub const HELLO: u8 = 1;
pub const REQUEST: u8 = 2;
/// `[session id: 36 ascii bytes][data]`
pub const INPUT: u8 = 3;
/// Reply to a `HOOK_QUERY` (JSON [`HookReply`]).
pub const HOOK_REPLY: u8 = 4;
// host → client
pub const HELLO_OK: u8 = 10;
pub const RESPONSE: u8 = 11;
/// `[subscription: u64 LE][data]`
pub const OUTPUT: u8 = 12;
pub const EVENT: u8 = 13;
/// A hook waits for a reply (Claude `Stop`, TD-023): the UI decides (JSON [`HookQuery`]).
pub const HOOK_QUERY: u8 = 14;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub token: String,
    pub protocol: u32,
    pub client_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookInfo {
    pub relay_executable: String,
    pub port: u16,
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloOk {
    pub protocol: u32,
    pub host_version: String,
    pub pid: u32,
    pub hook: Option<HookInfo>,
    pub live: Vec<LiveSession>,
    /// Number of queued events sent right after this frame (read during the handshake).
    #[serde(default)]
    pub pending: usize,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Op {
    Spawn {
        session: String,
        spec: SpawnSpec,
    },
    Resize {
        session: String,
        cols: u16,
        rows: u16,
    },
    Kill {
        session: String,
    },
    Attach {
        session: String,
        sub: u64,
    },
    Detach {
        session: String,
        sub: u64,
    },
    List,
    /// The UI is leaving: from now on events are queued for the next UI.
    Goodbye,
    /// Stop the host. With `stop_sessions`, sessions are terminated first; without it the host
    /// refuses to stop while sessions are running.
    Shutdown {
        stop_sessions: bool,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub op: Op,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub id: u64,
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub result: serde_json::Value,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventFrame {
    pub event: BackendEvent,
    pub replayed: bool,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookQuery {
    pub qid: u64,
    pub message: crate::hooks::HookMessage,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookReply {
    pub qid: u64,
    pub reply: Option<String>,
}

pub fn write_frame(w: &mut impl Write, kind: u8, payload: &[u8]) -> io::Result<()> {
    if payload.len() > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "frame too large",
        ));
    }
    let mut buf = Vec::with_capacity(payload.len() + 5);
    buf.push(kind);
    buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    buf.extend_from_slice(payload);
    w.write_all(&buf)?;
    w.flush()
}

pub fn write_json(w: &mut impl Write, kind: u8, v: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(v).map_err(io::Error::other)?;
    write_frame(w, kind, &bytes)
}

pub fn read_frame(r: &mut impl Read) -> io::Result<(u8, Vec<u8>)> {
    read_frame_max(r, MAX_FRAME)
}

/// Largest first frame (`HELLO`) accepted before the client is authenticated (B.7).
pub const MAX_HELLO_FRAME: usize = 4 * 1024;

/// [`read_frame`] with a smaller size limit (used before authentication).
pub fn read_frame_max(r: &mut impl Read, max: usize) -> io::Result<(u8, Vec<u8>)> {
    let mut head = [0u8; 5];
    r.read_exact(&mut head)?;
    let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if len > max {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let mut payload = vec![0u8; len];
    r.read_exact(&mut payload)?;
    Ok((head[0], payload))
}

pub fn parse<T: for<'de> Deserialize<'de>>(payload: &[u8]) -> io::Result<T> {
    serde_json::from_slice(payload).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_roundtrip_and_reject_oversized() {
        let mut buf = Vec::new();
        write_frame(&mut buf, INPUT, b"hello").unwrap();
        write_json(
            &mut buf,
            REQUEST,
            &Request {
                id: 7,
                op: Op::Kill {
                    session: "x".into(),
                },
            },
        )
        .unwrap();
        let mut r = &buf[..];
        assert_eq!(read_frame(&mut r).unwrap(), (INPUT, b"hello".to_vec()));
        let (k, p) = read_frame(&mut r).unwrap();
        assert_eq!(k, REQUEST);
        let req: Request = parse(&p).unwrap();
        assert_eq!(req.id, 7);
        assert!(matches!(req.op, Op::Kill { .. }));

        let mut bad = vec![INPUT];
        bad.extend_from_slice(&((MAX_FRAME as u32) + 1).to_le_bytes());
        assert!(read_frame(&mut &bad[..]).is_err());
    }
}
