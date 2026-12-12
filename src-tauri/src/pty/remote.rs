//! UI side of the detached host: a [`PtyBackend`] that forwards everything over the
//! authenticated loopback connection, and the code that launches the host when needed.

use super::host::{EndpointFile, read_endpoint};
use super::protocol::{self, *};
use super::{
    BackendEvent, BackendKind, EventHandler, HookResponder, LiveSession, OutputFn, PtyBackend,
    SpawnSpec,
};
use crate::error::{AppError, AppResult};
use crate::providers::HookEndpoint;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(10);

pub struct RemoteBackend {
    writer: Arc<Mutex<TcpStream>>,
    responder: Arc<Mutex<Option<HookResponder>>>,
    pending: Arc<Mutex<HashMap<u64, mpsc::Sender<Response>>>>,
    subs: Arc<Mutex<HashMap<u64, OutputFn>>>,
    next_id: AtomicU64,
    events: Arc<Mutex<EventState>>,
    alive: Arc<AtomicBool>,
    /// Set by [`Self::disconnect`]: an intentional close is not reported as a lost host.
    closing: Arc<AtomicBool>,
    hook: Option<HookEndpoint>,
    pub hello: HelloOk,
}

#[derive(Default)]
struct EventState {
    handler: Option<EventHandler>,
    backlog: Vec<(BackendEvent, bool)>,
}

#[derive(Debug)]
pub enum ConnectError {
    /// No host is listening (or the endpoint file is missing / stale).
    Unavailable(String),
    /// A host is running but speaks another protocol version.
    Incompatible(Arc<RemoteBackend>),
}

impl std::fmt::Debug for RemoteBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteBackend")
            .field("host_pid", &self.hello.pid)
            .finish()
    }
}

impl RemoteBackend {
    /// Connect to the host described by `endpoint`.
    pub fn connect_to(
        endpoint: &EndpointFile,
        client_version: &str,
    ) -> Result<Arc<Self>, ConnectError> {
        let unavailable = |e: std::io::Error| ConnectError::Unavailable(e.to_string());
        let stream = TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.port)),
            Duration::from_millis(800),
        )
        .map_err(unavailable)?;
        stream.set_nodelay(true).ok();
        let mut w = stream.try_clone().map_err(unavailable)?;
        write_json(
            &mut w,
            HELLO,
            &Hello {
                token: endpoint.token.clone(),
                protocol: PROTOCOL_VERSION,
                client_version: client_version.to_string(),
            },
        )
        .map_err(unavailable)?;
        let mut reader = stream.try_clone().map_err(unavailable)?;
        reader
            .set_read_timeout(Some(Duration::from_secs(5)))
            .map_err(unavailable)?;
        let hello: HelloOk = match read_frame(&mut reader).map_err(unavailable)? {
            (HELLO_OK, p) => protocol::parse(&p).map_err(unavailable)?,
            _ => return Err(ConnectError::Unavailable("unexpected handshake".into())),
        };
        // Events queued while no UI was connected are read now, so they are all in the backlog
        // before any handler is registered (deterministic replay order).
        let mut backlog = Vec::with_capacity(hello.pending);
        for _ in 0..hello.pending {
            match read_frame(&mut reader).map_err(unavailable)? {
                (EVENT, p) => {
                    if let Ok(ev) = protocol::parse::<EventFrame>(&p) {
                        backlog.push((ev.event, true));
                    }
                }
                _ => return Err(ConnectError::Unavailable("unexpected handshake".into())),
            }
        }
        reader.set_read_timeout(None).map_err(unavailable)?;
        let hook = hello.hook.as_ref().map(|h| HookEndpoint {
            relay_executable: PathBuf::from(&h.relay_executable),
            port: h.port,
            token: h.token.clone(),
        });
        let me = Arc::new(Self {
            writer: Arc::new(Mutex::new(w)),
            responder: Arc::default(),
            pending: Arc::default(),
            subs: Arc::default(),
            next_id: AtomicU64::new(1),
            events: Arc::new(Mutex::new(EventState {
                handler: None,
                backlog,
            })),
            alive: Arc::new(AtomicBool::new(true)),
            closing: Arc::new(AtomicBool::new(false)),
            hook,
            hello: hello.clone(),
        });
        me.start_reader(reader);
        if hello.protocol != PROTOCOL_VERSION {
            return Err(ConnectError::Incompatible(me));
        }
        Ok(me)
    }

    pub fn connect(data_dir: &Path, client_version: &str) -> Result<Arc<Self>, ConnectError> {
        let ep = read_endpoint(data_dir)
            .ok_or_else(|| ConnectError::Unavailable("no endpoint file".into()))?;
        Self::connect_to(&ep, client_version)
    }

    /// Connect to the running host, or start one. An idle host speaking another protocol
    /// version (e.g. after an update) is replaced; a busy one is left alone and an error is
    /// returned so the caller can fall back to in-process sessions.
    pub fn connect_or_launch(data_dir: &Path, client_version: &str) -> AppResult<Arc<Self>> {
        Self::connect_or_launch_with(data_dir, client_version, None)
    }

    /// Same, with an explicit DevCorePilot executable for the host (tools and tests).
    pub fn connect_or_launch_with(
        data_dir: &Path,
        client_version: &str,
        exe: Option<&Path>,
    ) -> AppResult<Arc<Self>> {
        match Self::connect(data_dir, client_version) {
            Ok(me) => return Ok(me),
            Err(ConnectError::Incompatible(old)) => {
                if !old.hello.live.is_empty() {
                    return Err(AppError::Process(format!(
                        "a session host of another version (v{}) is still running {} session(s)",
                        old.hello.host_version,
                        old.hello.live.len()
                    )));
                }
                let _ = old.shutdown(false);
                let end = Instant::now() + Duration::from_secs(3);
                while crate::session::process::is_alive(old.hello.pid) && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            Err(ConnectError::Unavailable(_)) => {}
        }
        let previous = read_endpoint(data_dir).map(|e| e.pid);
        launch_host(data_dir, exe)?;
        let end = Instant::now() + LAUNCH_TIMEOUT;
        let mut last = String::new();
        while Instant::now() < end {
            std::thread::sleep(Duration::from_millis(100));
            match read_endpoint(data_dir) {
                Some(ep)
                    if Some(ep.pid) != previous || crate::session::process::is_alive(ep.pid) =>
                {
                    match Self::connect_to(&ep, client_version) {
                        Ok(me) => return Ok(me),
                        Err(ConnectError::Unavailable(e)) => last = e,
                        Err(ConnectError::Incompatible(_)) => {
                            return Err(AppError::Process("session host version mismatch".into()));
                        }
                    }
                }
                _ => {}
            }
        }
        Err(AppError::Process(format!(
            "the session host did not start in time {last}"
        )))
    }

    fn start_reader(self: &Arc<Self>, mut reader: TcpStream) {
        let pending = self.pending.clone();
        let responder = self.responder.clone();
        let writer = self.writer.clone();
        let subs = self.subs.clone();
        let alive = self.alive.clone();
        let closing = self.closing.clone();
        let events = self.events.clone();
        // Events are handled on their own thread so a handler may call back into the backend.
        let (tx, rx) = mpsc::channel::<(BackendEvent, bool)>();
        let _ = std::thread::Builder::new()
            .name("host-events".into())
            .spawn(move || {
                for (ev, replayed) in rx {
                    let handler = {
                        let mut st = events.lock();
                        match &st.handler {
                            Some(h) => h.clone(),
                            None => {
                                st.backlog.push((ev, replayed));
                                continue;
                            }
                        }
                    };
                    handler(ev, replayed);
                }
            });
        let _ = std::thread::Builder::new()
            .name("host-reader".into())
            .spawn(move || {
                loop {
                    match read_frame(&mut reader) {
                        Ok((RESPONSE, p)) => {
                            if let Ok(r) = protocol::parse::<Response>(&p)
                                && let Some(tx) = pending.lock().remove(&r.id)
                            {
                                let _ = tx.send(r);
                            }
                        }
                        Ok((OUTPUT, p)) if p.len() >= 8 => {
                            let sub = u64::from_le_bytes(p[..8].try_into().expect("8 bytes"));
                            if let Some(f) = subs.lock().get(&sub) {
                                f(&p[8..]);
                            }
                        }
                        Ok((HOOK_QUERY, p)) => {
                            // Answered on its own thread: the responder may use the database.
                            if let Ok(q) = protocol::parse::<HookQuery>(&p) {
                                let (responder, writer) = (responder.clone(), writer.clone());
                                std::thread::spawn(move || {
                                    let r = responder.lock().clone();
                                    let reply = r.and_then(|r| r(&q.message));
                                    let _ = write_json(
                                        &mut *writer.lock(),
                                        HOOK_REPLY,
                                        &HookReply { qid: q.qid, reply },
                                    );
                                });
                            }
                        }
                        Ok((EVENT, p)) => {
                            if let Ok(ev) = protocol::parse::<EventFrame>(&p) {
                                let _ = tx.send((ev.event, ev.replayed));
                            }
                        }
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
                alive.store(false, Ordering::SeqCst);
                pending.lock().clear();
                if !closing.load(Ordering::SeqCst) {
                    let _ = tx.send((BackendEvent::HostLost, false));
                }
            });
    }

    /// Close the connection (the host keeps the sessions and queues their events).
    pub fn disconnect(&self) {
        // Tell the host first (acknowledged): events after this point are queued, not lost.
        let _ = self.request(Op::Goodbye);
        self.closing.store(true, Ordering::SeqCst);
        self.alive.store(false, Ordering::SeqCst);
        let _ = self.writer.lock().shutdown(std::net::Shutdown::Both);
    }

    pub fn is_connected(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn request(&self, op: Op) -> AppResult<serde_json::Value> {
        if !self.is_connected() {
            return Err(AppError::Process(
                "the session host is not reachable".into(),
            ));
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        self.pending.lock().insert(id, tx);
        // The reader marks the connection dead, then drops every pending request. Registered
        // after that, this one would wait the whole timeout for an answer that cannot come.
        if !self.is_connected() {
            self.pending.lock().remove(&id);
            return Err(AppError::Process(
                "the session host is not reachable".into(),
            ));
        }
        if let Err(e) = write_json(&mut *self.writer.lock(), REQUEST, &Request { id, op }) {
            self.pending.lock().remove(&id);
            return Err(AppError::Process(format!("session host: {e}")));
        }
        match rx.recv_timeout(REQUEST_TIMEOUT) {
            Ok(r) if r.ok => Ok(r.result),
            Ok(r) => Err(AppError::Process(
                r.error.unwrap_or_else(|| "session host error".into()),
            )),
            Err(_) => {
                self.pending.lock().remove(&id);
                Err(AppError::Process("the session host did not answer".into()))
            }
        }
    }

    /// Ask the host to exit. Without `stop_sessions` it refuses while sessions run.
    pub fn shutdown(&self, stop_sessions: bool) -> AppResult<()> {
        self.request(Op::Shutdown { stop_sessions }).map(|_| ())
    }
}

impl PtyBackend for RemoteBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::DetachedHost
    }

    fn hook_endpoint(&self) -> Option<HookEndpoint> {
        self.hook.clone()
    }

    fn set_hook_responder(&self, responder: HookResponder) {
        *self.responder.lock() = Some(responder);
    }

    fn set_event_handler(&self, handler: EventHandler) {
        let backlog = {
            let mut st = self.events.lock();
            st.handler = Some(handler.clone());
            std::mem::take(&mut st.backlog)
        };
        for (ev, replayed) in backlog {
            handler(ev, replayed);
        }
    }

    fn spawn(&self, id: &str, spec: SpawnSpec) -> AppResult<Option<u32>> {
        let v = self.request(Op::Spawn {
            session: id.to_string(),
            spec,
        })?;
        Ok(v.as_u64().map(|p| p as u32))
    }

    fn write(&self, id: &str, data: &[u8]) -> AppResult<()> {
        if !self.is_connected() || id.len() != 36 {
            return Err(AppError::Process(
                "the session host is not reachable".into(),
            ));
        }
        let mut frame = Vec::with_capacity(36 + data.len());
        frame.extend_from_slice(id.as_bytes());
        frame.extend_from_slice(data);
        write_frame(&mut *self.writer.lock(), INPUT, &frame)
            .map_err(|e| AppError::Process(format!("session host: {e}")))
    }

    fn resize(&self, id: &str, cols: u16, rows: u16) -> AppResult<()> {
        self.request(Op::Resize {
            session: id.to_string(),
            cols,
            rows,
        })
        .map(|_| ())
    }

    fn kill(&self, id: &str) -> AppResult<()> {
        self.request(Op::Kill {
            session: id.to_string(),
        })
        .map(|_| ())
    }

    fn attach(&self, id: &str, f: OutputFn) -> AppResult<u64> {
        let sub = self.next_id.fetch_add(1, Ordering::Relaxed);
        // Registered before the request: the scrollback replay arrives before the response.
        self.subs.lock().insert(sub, f);
        match self.request(Op::Attach {
            session: id.to_string(),
            sub,
        }) {
            Ok(_) => Ok(sub),
            Err(e) => {
                self.subs.lock().remove(&sub);
                Err(e)
            }
        }
    }

    fn detach(&self, id: &str, sub: u64) {
        self.subs.lock().remove(&sub);
        let _ = self.request(Op::Detach {
            session: id.to_string(),
            sub,
        });
    }

    fn live(&self) -> Vec<LiveSession> {
        self.live_checked().unwrap_or_default()
    }

    fn connected(&self) -> bool {
        self.is_connected()
    }

    fn live_checked(&self) -> Option<Vec<LiveSession>> {
        self.request(Op::List)
            .ok()
            .and_then(|v| serde_json::from_value(v).ok())
    }
}

// ───────────── launching the host ─────────────

/// Executable used for the host. On Windows a running executable cannot be replaced, so the
/// host runs from a versioned copy (`devcorepilot-host-<hash>.exe`) in the data directory:
/// the app can be rebuilt or updated while sessions keep running.
fn host_executable(data_dir: &Path, exe: Option<&Path>) -> AppResult<PathBuf> {
    let exe = match exe {
        Some(e) => e.to_path_buf(),
        None => std::env::current_exe()?,
    };
    if !cfg!(windows) {
        return Ok(exe);
    }
    use std::hash::{Hash, Hasher};
    let meta = std::fs::metadata(&exe)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    meta.len().hash(&mut h);
    meta.modified().ok().hash(&mut h);
    env!("CARGO_PKG_VERSION").hash(&mut h);
    let bin = super::host::host_dir(data_dir).join("bin");
    std::fs::create_dir_all(&bin)?;
    let name = format!(
        "devcorepilot-host-{:012x}.exe",
        h.finish() & 0xffff_ffff_ffff
    );
    let target = bin.join(&name);
    if !target.exists() {
        let tmp = bin.join(format!("{name}.tmp"));
        std::fs::copy(&exe, &tmp)?;
        std::fs::rename(&tmp, &target)?;
    }
    // Old copies that are not running anymore are removed (a running one is locked by Windows).
    if let Ok(rd) = std::fs::read_dir(&bin) {
        for e in rd.flatten() {
            if e.file_name() != std::ffi::OsStr::new(&name) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(target)
}

/// Start the host fully detached from the UI process (own process group / session, no console,
/// outside the UI's job object), so closing or killing the UI does not take it down.
pub fn launch_host(data_dir: &Path, exe: Option<&Path>) -> AppResult<()> {
    let exe = host_executable(data_dir, exe)?;
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("pty-host")
        .arg("--data-dir")
        .arg(data_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // The UI's own Claude Code markers must not leak into the host (they would reach agents).
    for k in crate::session::PARENT_SESSION_MARKERS {
        cmd.env_remove(k);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB);
        if let Ok(mut child) = cmd.spawn() {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return Ok(());
        }
        // The UI's job may forbid breakaway: start without it.
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0).arg0("devcorepilot-host");
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| AppError::Process(format!("cannot start the session host: {e}")))?;
    // Reap the host if it exits while the UI is still running (no zombie on Unix).
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
