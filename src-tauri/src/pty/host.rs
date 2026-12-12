//! The detached session host: `devcorepilot pty-host --data-dir <dir>` (TD-007).
//!
//! It owns the PTYs (through a [`LocalBackend`]) and the hook server, so agent sessions and
//! their measured statuses survive the UI being closed or quit. One UI client is served at a
//! time over loopback TCP; the client authenticates with the random token written to
//! `<data>/host/endpoint.json` (user-private file). Events that happen while no UI is connected
//! are queued and replayed (flagged `replayed`) on the next connection.
//!
//! The host exits on its own after [`IDLE_EXIT`] with no session and no client.

use super::protocol::{self, *};
use super::{BackendEvent, LocalBackend, PtyBackend, scrollback_dir, valid_id};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub const IDLE_EXIT: Duration = Duration::from_secs(60);
const MAX_PENDING_EVENTS: usize = 20_000;
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EndpointFile {
    pub port: u16,
    pub token: String,
    pub pid: u32,
    pub protocol: u32,
    pub version: String,
}

pub fn host_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("host")
}

pub fn endpoint_path(data_dir: &Path) -> PathBuf {
    host_dir(data_dir).join("endpoint.json")
}

pub fn read_endpoint(data_dir: &Path) -> Option<EndpointFile> {
    serde_json::from_slice(&std::fs::read(endpoint_path(data_dir)).ok()?).ok()
}

/// Write a file readable only by the current user (0600 on Unix; on Windows the per-user
/// app-data folder is already private to the user).
fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

struct Conn {
    id: u64,
    writer: Arc<Mutex<TcpStream>>,
    subs: Vec<(String, u64)>,
}

struct Slot {
    conn: Option<Conn>,
    pending: VecDeque<BackendEvent>,
    idle_since: Instant,
}

struct Host {
    backend: Arc<LocalBackend>,
    slot: Mutex<Slot>,
    token: String,
    version: String,
    data_dir: PathBuf,
    next_conn: AtomicU64,
    /// Running inside another process (tests): never call `process::exit`.
    in_process: bool,
    /// Hook queries waiting for the UI's reply.
    replies: Mutex<std::collections::HashMap<u64, std::sync::mpsc::Sender<Option<String>>>>,
}

/// Entry point of the `pty-host` subcommand. Returns the process exit code.
pub fn run_host(args: &[String]) -> i32 {
    let Some(data_dir) = args
        .iter()
        .position(|a| a == "--data-dir")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
    else {
        eprintln!("usage: devcorepilot pty-host --data-dir <dir>");
        return 2;
    };
    match serve(&data_dir, env!("CARGO_PKG_VERSION"), None) {
        Ok(()) => 0,
        Err(e) => {
            log::error!("pty host failed: {e}");
            1
        }
    }
}

/// Run the host until it is shut down or idle. `ready` receives the endpoint once listening
/// (used by tests that run the host in-process).
pub fn serve(
    data_dir: &Path,
    version: &str,
    ready: Option<std::sync::mpsc::Sender<EndpointFile>>,
) -> std::io::Result<()> {
    let dir = host_dir(data_dir);
    std::fs::create_dir_all(&dir)?;
    if ready.is_none() {
        // Detached process: no console, log to a file next to the endpoint.
        if let Ok(f) = std::fs::File::create(dir.join("host.log")) {
            let _ =
                env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
                    .target(env_logger::Target::Pipe(Box::new(f)))
                    .try_init();
        }
    }
    // A single host per data directory: the lock is held for the whole process lifetime.
    let lock = std::fs::File::create(dir.join("host.lock"))?;
    if lock.try_lock().is_err() {
        log::info!("another host already owns {}", dir.display());
        return Ok(());
    }

    let backend = LocalBackend::new(Some(scrollback_dir(data_dir)));
    if let Err(e) = backend.start_hook_server(std::env::current_exe()?) {
        log::error!("hook server unavailable, statuses will be estimated: {e}");
    }
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
    let port = listener.local_addr()?.port();
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let host = Arc::new(Host {
        backend: backend.clone(),
        slot: Mutex::new(Slot {
            conn: None,
            pending: VecDeque::new(),
            idle_since: Instant::now(),
        }),
        token: token.clone(),
        version: version.to_string(),
        data_dir: data_dir.to_path_buf(),
        next_conn: AtomicU64::new(1),
        in_process: ready.is_some(),
        replies: Mutex::new(std::collections::HashMap::new()),
    });
    {
        let weak = Arc::downgrade(&host);
        let weak2 = Arc::downgrade(&host);
        backend.set_hook_responder(Arc::new(move |msg| {
            weak2.upgrade().and_then(|h| h.ask_client(msg))
        }));
        backend.set_event_handler(Arc::new(move |ev, _| {
            if let Some(h) = weak.upgrade() {
                h.dispatch(ev);
            }
        }));
    }
    let endpoint = EndpointFile {
        port,
        token,
        pid: std::process::id(),
        protocol: PROTOCOL_VERSION,
        version: version.to_string(),
    };
    write_private(
        &endpoint_path(data_dir),
        &serde_json::to_vec(&endpoint).map_err(std::io::Error::other)?,
    )?;
    log::info!(
        "pty host {} listening on 127.0.0.1:{port}",
        std::process::id()
    );
    if let Some(tx) = ready {
        let _ = tx.send(endpoint);
    }

    {
        let host = host.clone();
        std::thread::Builder::new()
            .name("host-idle".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(2));
                    let idle = {
                        let s = host.slot.lock();
                        s.conn.is_none() && s.idle_since.elapsed() >= IDLE_EXIT
                    };
                    if idle && !host.in_process && host.backend.live().is_empty() {
                        log::info!("idle: no session and no client, exiting");
                        host.exit();
                    }
                }
            })?;
    }

    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        // Connections still in their handshake are limited (B.7): an unauthenticated peer
        // cannot pile up threads.
        if PENDING.fetch_add(1, Ordering::SeqCst) >= MAX_PENDING {
            PENDING.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let host = host.clone();
        let spawned = std::thread::Builder::new()
            .name("host-conn".into())
            .spawn(move || host.handle(stream));
        if spawned.is_err() {
            PENDING.fetch_sub(1, Ordering::SeqCst);
        }
    }
    drop(lock);
    Ok(())
}

/// Connections that have not completed their handshake yet.
static PENDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const MAX_PENDING: usize = 16;

/// Releases a [`PENDING`] slot once the handshake is over (accepted or not).
struct PendingSlot(bool);
impl PendingSlot {
    fn release(&mut self) {
        if !self.0 {
            self.0 = true;
            PENDING.fetch_sub(1, Ordering::SeqCst);
        }
    }
}
impl Drop for PendingSlot {
    fn drop(&mut self) {
        self.release();
    }
}

impl Host {
    /// Ask the connected UI what to deliver for a hook waiting for a reply (TD-023). Without a
    /// UI, or if it does not answer in time, nothing is delivered and the agent stops normally.
    fn ask_client(&self, message: &crate::hooks::HookMessage) -> Option<String> {
        let writer = self.slot.lock().conn.as_ref().map(|c| c.writer.clone())?;
        let qid = self.next_conn.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = std::sync::mpsc::channel();
        self.replies.lock().insert(qid, tx);
        let q = HookQuery {
            qid,
            message: message.clone(),
        };
        if write_json(&mut *writer.lock(), HOOK_QUERY, &q).is_err() {
            self.replies.lock().remove(&qid);
            return None;
        }
        let reply = rx.recv_timeout(crate::hooks::REPLY_DEADLINE).ok().flatten();
        self.replies.lock().remove(&qid);
        reply
    }

    fn exit(&self) -> ! {
        // Only remove the endpoint if it is still ours.
        if read_endpoint(&self.data_dir).is_some_and(|e| e.pid == std::process::id()) {
            let _ = std::fs::remove_file(endpoint_path(&self.data_dir));
        }
        std::process::exit(0)
    }

    /// Forward an event to the connected UI, or queue it for the next one.
    fn dispatch(&self, ev: BackendEvent) {
        let mut s = self.slot.lock();
        if let Some(c) = &s.conn {
            let frame = EventFrame {
                event: ev.clone(),
                replayed: false,
            };
            if write_json(&mut *c.writer.lock(), EVENT, &frame).is_ok() {
                return;
            }
            // Dead client: forget it so the following events are queued too.
            let c = s.conn.take().expect("checked");
            self.drop_conn_subs(&c);
            s.idle_since = Instant::now();
        }
        if s.pending.len() >= MAX_PENDING_EVENTS {
            s.pending.pop_front();
        }
        s.pending.push_back(ev);
    }

    fn handle(self: Arc<Self>, stream: TcpStream) {
        let mut pending = PendingSlot(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
        let _ = stream.set_nodelay(true);
        let mut reader = match stream.try_clone() {
            Ok(r) => r,
            Err(_) => return,
        };
        let hello: Hello = match protocol::read_frame_max(&mut reader, protocol::MAX_HELLO_FRAME) {
            Ok((HELLO, p)) => match protocol::parse(&p) {
                Ok(h) => h,
                Err(_) => return,
            },
            _ => return,
        };
        if !constant_time_eq(hello.token.as_bytes(), self.token.as_bytes()) {
            log::warn!("client rejected: bad token");
            return;
        }
        pending.release();
        let _ = reader.set_read_timeout(None);
        let conn_id = self.next_conn.fetch_add(1, Ordering::Relaxed);
        let writer = Arc::new(Mutex::new(stream));
        {
            let mut s = self.slot.lock();
            // One UI at a time: a new authenticated client replaces the previous one.
            if let Some(old) = s.conn.take() {
                self.drop_conn_subs(&old);
                let _ = old.writer.lock().shutdown(std::net::Shutdown::Both);
            }
            let hook = self.backend.hook_endpoint().map(|h| HookInfo {
                relay_executable: h.relay_executable.to_string_lossy().into_owned(),
                port: h.port,
                token: h.token,
            });
            let ok = HelloOk {
                protocol: PROTOCOL_VERSION,
                host_version: self.version.clone(),
                pid: std::process::id(),
                hook,
                live: self.backend.live(),
                pending: s.pending.len(),
            };
            let mut w = writer.lock();
            if write_json(&mut *w, HELLO_OK, &ok).is_err() {
                return;
            }
            while let Some(ev) = s.pending.pop_front() {
                let frame = EventFrame {
                    event: ev,
                    replayed: true,
                };
                if write_json(&mut *w, EVENT, &frame).is_err() {
                    return;
                }
            }
            drop(w);
            s.conn = Some(Conn {
                id: conn_id,
                writer: writer.clone(),
                subs: Vec::new(),
            });
            log::info!(
                "client {conn_id} connected (v{}, protocol {})",
                hello.client_version,
                hello.protocol
            );
        }

        loop {
            match read_frame(&mut reader) {
                Ok((REQUEST, p)) => {
                    let Ok(req) = protocol::parse::<Request>(&p) else {
                        break;
                    };
                    let id = req.id;
                    let res = self.op(conn_id, &writer, req.op);
                    let resp = match res {
                        Ok(result) => Response {
                            id,
                            ok: true,
                            error: None,
                            result,
                        },
                        Err(e) => Response {
                            id,
                            ok: false,
                            error: Some(e),
                            result: serde_json::Value::Null,
                        },
                    };
                    if write_json(&mut *writer.lock(), RESPONSE, &resp).is_err() {
                        break;
                    }
                }
                Ok((HOOK_REPLY, p)) => {
                    if let Ok(r) = protocol::parse::<HookReply>(&p)
                        && let Some(tx) = self.replies.lock().remove(&r.qid)
                    {
                        let _ = tx.send(r.reply);
                    }
                }
                Ok((INPUT, p)) if p.len() >= 36 => {
                    if let Ok(session) = std::str::from_utf8(&p[..36]) {
                        let _ = self.backend.write(session, &p[36..]);
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let mut s = self.slot.lock();
        if s.conn.as_ref().is_some_and(|c| c.id == conn_id) {
            let c = s.conn.take().expect("checked");
            self.drop_conn_subs(&c);
            s.idle_since = Instant::now();
            log::info!("client {conn_id} disconnected");
        }
        drop(s);
        let _ = writer.lock().shutdown(std::net::Shutdown::Both);
    }

    fn drop_conn_subs(&self, c: &Conn) {
        for (session, sub) in &c.subs {
            self.backend.detach(session, *sub);
        }
    }

    fn op(
        &self,
        conn_id: u64,
        writer: &Arc<Mutex<TcpStream>>,
        op: Op,
    ) -> Result<serde_json::Value, String> {
        let check = |s: &str| {
            if valid_id(s) {
                Ok(())
            } else {
                Err("invalid session id".to_string())
            }
        };
        match op {
            Op::Spawn { session, spec } => {
                check(&session)?;
                let pid = self
                    .backend
                    .spawn(&session, spec)
                    .map_err(|e| e.to_string())?;
                Ok(serde_json::json!(pid))
            }
            Op::Resize {
                session,
                cols,
                rows,
            } => {
                check(&session)?;
                self.backend
                    .resize(&session, cols, rows)
                    .map_err(|e| e.to_string())?;
                Ok(serde_json::Value::Null)
            }
            Op::Kill { session } => {
                check(&session)?;
                self.backend.kill(&session).map_err(|e| e.to_string())?;
                Ok(serde_json::Value::Null)
            }
            Op::Attach { session, sub } => {
                check(&session)?;
                let w = writer.clone();
                self.backend
                    .attach_with(
                        &session,
                        sub,
                        Box::new(move |bytes| {
                            let mut frame = Vec::with_capacity(bytes.len() + 8);
                            frame.extend_from_slice(&sub.to_le_bytes());
                            frame.extend_from_slice(bytes);
                            let _ = write_frame(&mut *w.lock(), OUTPUT, &frame);
                        }),
                    )
                    .map_err(|e| e.to_string())?;
                let mut s = self.slot.lock();
                match s.conn.as_mut() {
                    Some(c) if c.id == conn_id => c.subs.push((session, sub)),
                    // The connection was replaced meanwhile: do not leak the subscription.
                    _ => self.backend.detach(&session, sub),
                }
                Ok(serde_json::Value::Null)
            }
            Op::Detach { session, sub } => {
                self.backend.detach(&session, sub);
                if let Some(c) = self.slot.lock().conn.as_mut() {
                    c.subs.retain(|(s, n)| !(s == &session && *n == sub));
                }
                Ok(serde_json::Value::Null)
            }
            Op::List => Ok(serde_json::to_value(self.backend.live()).unwrap_or_default()),
            Op::Goodbye => {
                let mut s = self.slot.lock();
                if s.conn.as_ref().is_some_and(|c| c.id == conn_id) {
                    let c = s.conn.take().expect("checked");
                    self.drop_conn_subs(&c);
                    s.idle_since = Instant::now();
                }
                Ok(serde_json::Value::Null)
            }
            Op::Shutdown { stop_sessions } => {
                if !self.backend.live().is_empty() {
                    if !stop_sessions {
                        return Err("sessions are still running".into());
                    }
                    self.backend.kill_all();
                    let end = Instant::now() + Duration::from_secs(5);
                    while !self.backend.live().is_empty() && Instant::now() < end {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
                if self.in_process {
                    return Ok(serde_json::Value::Null);
                }
                let data_dir = self.data_dir.clone();
                std::thread::spawn(move || {
                    // Let the response (and the exit events) reach the client first.
                    std::thread::sleep(Duration::from_millis(300));
                    if read_endpoint(&data_dir).is_some_and(|e| e.pid == std::process::id()) {
                        let _ = std::fs::remove_file(endpoint_path(&data_dir));
                    }
                    std::process::exit(0);
                });
                Ok(serde_json::Value::Null)
            }
        }
    }
}
