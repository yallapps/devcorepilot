//! PTY backends (TD-007).
//!
//! The session manager never touches a PTY directly: it talks to a [`PtyBackend`].
//! - [`LocalBackend`] owns PTYs in the current process. It is used in-process (persistent mode
//!   disabled) and *inside* the detached host.
//! - [`remote::RemoteBackend`] forwards every call to the detached `devcorepilot-host` process
//!   (see [`host`]) over an authenticated loopback connection, so sessions survive the UI.

pub mod host;
pub mod protocol;
pub mod remote;

use crate::error::{AppError, AppResult};
use crate::hooks::{HookMessage, HookServer};
use crate::providers::HookEndpoint;
use parking_lot::Mutex;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

/// Scrollback kept in memory per session for re-attaching views (bytes).
pub const SCROLLBACK_CAP: usize = 4 * 1024 * 1024;
/// Tail of the scrollback persisted on disk, replayed read-only after the session ended.
pub const SAVED_SCROLLBACK_CAP: usize = 1024 * 1024;
const FLUSH_EVERY: Duration = Duration::from_secs(5);

pub type OutputFn = Box<dyn Fn(&[u8]) + Send + Sync>;
/// `(event, replayed)`: `replayed` is true for events that happened while no UI was connected.
pub type EventHandler = Arc<dyn Fn(BackendEvent, bool) + Send + Sync>;
/// Decides what to deliver when a hook waits for a reply (Claude `Stop`, TD-023).
pub type HookResponder = Arc<dyn Fn(&HookMessage) -> Option<String> + Send + Sync>;
/// Payload key added to a hook message whose turn-end reply delivered a prompt.
pub const DELIVERED_KEY: &str = "devcorepilot_delivered";

/// Everything needed to start a process in a PTY. The environment is complete (the child does
/// not inherit the backend's environment), so a long-lived host always uses the UI's current one.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub env: Vec<(String, String)>,
    pub cols: u16,
    pub rows: u16,
}

/// Debug output never shows environment values (they may contain secrets from the vault).
impl std::fmt::Debug for SpawnSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpawnSpec")
            .field("program", &self.program)
            .field("args", &self.args)
            .field("cwd", &self.cwd)
            .field(
                "env",
                &format_args!("<{} variables, values hidden>", self.env.len()),
            )
            .field("cols", &self.cols)
            .field("rows", &self.rows)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum BackendEvent {
    FirstOutput {
        id: String,
    },
    Exited {
        id: String,
        code: Option<i64>,
        success: bool,
    },
    Hook {
        message: HookMessage,
    },
    /// The connection to the detached host was lost: its sessions cannot be controlled anymore.
    HostLost,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LiveSession {
    pub id: String,
    pub pid: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackendKind {
    InProcess,
    DetachedHost,
}

pub trait PtyBackend: Send + Sync {
    fn kind(&self) -> BackendKind;
    fn hook_endpoint(&self) -> Option<HookEndpoint>;
    fn set_event_handler(&self, handler: EventHandler);
    /// Who answers hooks that wait for a reply (turn-end delivery).
    fn set_hook_responder(&self, responder: HookResponder);
    /// Start a process; returns its PID.
    fn spawn(&self, id: &str, spec: SpawnSpec) -> AppResult<Option<u32>>;
    fn write(&self, id: &str, data: &[u8]) -> AppResult<()>;
    fn resize(&self, id: &str, cols: u16, rows: u16) -> AppResult<()>;
    /// Terminate the process tree of a session.
    fn kill(&self, id: &str) -> AppResult<()>;
    /// Subscribe to output. The scrollback is replayed first, atomically with registration.
    fn attach(&self, id: &str, f: OutputFn) -> AppResult<u64>;
    fn detach(&self, id: &str, sub: u64);
    /// Sessions currently owned by the backend.
    fn live(&self) -> Vec<LiveSession>;
    /// Like [`live`](Self::live), but `None` when the backend could not answer (connection gone):
    /// an unknown list, not an empty one.
    fn live_checked(&self) -> Option<Vec<LiveSession>> {
        Some(self.live())
    }
    /// Whether the backend can still be used (a host connection can be lost or taken).
    fn connected(&self) -> bool {
        true
    }
}

/// Session ids are UUIDs; anything else is refused before it can reach a file path.
pub fn valid_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

pub fn pty_size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        cols: cols.clamp(20, 1000),
        rows: rows.clamp(5, 500),
        pixel_width: 0,
        pixel_height: 0,
    }
}

// ───────────── saved scrollback ─────────────

pub fn scrollback_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("scrollback")
}

fn scrollback_file(dir: &Path, id: &str) -> Option<PathBuf> {
    valid_id(id).then(|| dir.join(format!("{id}.log")))
}

/// Last terminal output saved for a session (live or ended), if any.
pub fn read_saved_scrollback(dir: &Path, id: &str) -> Option<Vec<u8>> {
    std::fs::read(scrollback_file(dir, id)?).ok()
}

pub fn delete_saved_scrollback(dir: &Path, id: &str) {
    if let Some(p) = scrollback_file(dir, id) {
        let _ = std::fs::remove_file(p);
    }
}

fn save_scrollback(dir: &Path, id: &str, data: &[u8]) {
    let Some(path) = scrollback_file(dir, id) else {
        return;
    };
    let tail = &data[data.len().saturating_sub(SAVED_SCROLLBACK_CAP)..];
    // Start at a line boundary so the replay never begins in the middle of an escape sequence.
    let start = if data.len() > SAVED_SCROLLBACK_CAP {
        tail.iter().position(|b| *b == b'\n').map_or(0, |p| p + 1)
    } else {
        0
    };
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, &tail[start..]).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

// ───────────── local backend ─────────────

struct Output {
    scrollback: Vec<u8>,
    subscribers: HashMap<u64, OutputFn>,
}

struct Pty {
    pid: Option<u32>,
    writer: Mutex<Box<dyn Write + Send>>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    output: Mutex<Output>,
    saw_output: AtomicBool,
    dirty: AtomicBool,
}

pub struct LocalBackend {
    sessions: Mutex<HashMap<String, Arc<Pty>>>,
    handler: Mutex<Option<EventHandler>>,
    responder: Mutex<Option<HookResponder>>,
    hook: Mutex<Option<HookEndpoint>>,
    scrollback_dir: Option<PathBuf>,
    next_sub: AtomicU64,
    me: Weak<LocalBackend>,
}

impl LocalBackend {
    /// `scrollback_dir`: where the scrollback tail is persisted (None = memory only).
    pub fn new(scrollback_dir: Option<PathBuf>) -> Arc<Self> {
        if let Some(d) = &scrollback_dir {
            let _ = std::fs::create_dir_all(d);
        }
        let me = Arc::new_cyclic(|me| Self {
            sessions: Mutex::new(HashMap::new()),
            handler: Mutex::new(None),
            responder: Mutex::new(None),
            hook: Mutex::new(None),
            scrollback_dir,
            next_sub: AtomicU64::new(1),
            me: me.clone(),
        });
        if me.scrollback_dir.is_some() {
            let weak = Arc::downgrade(&me);
            let _ = std::thread::Builder::new()
                .name("scrollback-flush".into())
                .spawn(move || flush_loop(weak));
        }
        me
    }

    /// Start the loopback hook server; its events are delivered as [`BackendEvent::Hook`].
    pub fn start_hook_server(self: &Arc<Self>, relay_executable: PathBuf) -> std::io::Result<()> {
        let weak = Arc::downgrade(self);
        let server = HookServer::start(Arc::new(move |mut msg: HookMessage| {
            let Some(me) = weak.upgrade() else {
                return None.into();
            };
            // Turn-end delivery (TD-023): ask the responder first; the event is reported once the
            // reply was written, with the text attached only if it reached the waiting relay, so
            // the manager records what the agent really got.
            let responder = me.responder.lock().clone();
            let asked = std::time::Instant::now();
            let reply = if msg.want_reply {
                responder.and_then(|r| r(&msg))
            } else {
                None
            }
            .filter(|_| asked.elapsed() <= crate::hooks::REPLY_DEADLINE);
            let sent = reply.clone();
            crate::hooks::HookAnswer {
                reply,
                then: Some(Box::new(move |delivered| {
                    if let (true, Some(text), Some(obj)) =
                        (delivered, sent, msg.payload.as_object_mut())
                    {
                        obj.insert(DELIVERED_KEY.into(), serde_json::json!(text));
                    }
                    me.emit(BackendEvent::Hook { message: msg });
                })),
            }
        }))?;
        *self.hook.lock() = Some(HookEndpoint {
            relay_executable,
            port: server.port,
            token: server.token,
        });
        Ok(())
    }

    fn emit(&self, ev: BackendEvent) {
        let h = self.handler.lock().clone();
        if let Some(h) = h {
            h(ev, false);
        }
    }

    fn get(&self, id: &str) -> AppResult<Arc<Pty>> {
        self.sessions
            .lock()
            .get(id)
            .cloned()
            .ok_or_else(|| AppError::Conflict("session is not running".into()))
    }

    /// Subscribe with a caller-chosen id (used by the host, whose client allocates ids).
    pub fn attach_with(&self, id: &str, sub: u64, f: OutputFn) -> AppResult<()> {
        let pty = self.get(id)?;
        let mut out = pty.output.lock();
        if !out.scrollback.is_empty() {
            f(&out.scrollback);
        }
        out.subscribers.insert(sub, f);
        Ok(())
    }

    pub fn kill_all(&self) -> usize {
        let ids: Vec<String> = self.sessions.lock().keys().cloned().collect();
        for id in &ids {
            let _ = self.kill(id);
        }
        ids.len()
    }

    fn flush_dirty(&self) {
        let Some(dir) = &self.scrollback_dir else {
            return;
        };
        let snapshot: Vec<(String, Arc<Pty>)> = self
            .sessions
            .lock()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (id, pty) in snapshot {
            if pty.dirty.swap(false, Ordering::Relaxed) {
                let data = {
                    let out = pty.output.lock();
                    let n = out.scrollback.len();
                    out.scrollback[n.saturating_sub(SAVED_SCROLLBACK_CAP + 4096)..].to_vec()
                };
                save_scrollback(dir, &id, &data);
            }
        }
    }
}

fn flush_loop(weak: Weak<LocalBackend>) {
    loop {
        std::thread::sleep(FLUSH_EVERY);
        match weak.upgrade() {
            Some(me) => me.flush_dirty(),
            None => return,
        }
    }
}

impl PtyBackend for LocalBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::InProcess
    }

    fn hook_endpoint(&self) -> Option<HookEndpoint> {
        self.hook.lock().clone()
    }

    fn set_hook_responder(&self, responder: HookResponder) {
        *self.responder.lock() = Some(responder);
    }

    fn set_event_handler(&self, handler: EventHandler) {
        *self.handler.lock() = Some(handler);
    }

    fn spawn(&self, id: &str, spec: SpawnSpec) -> AppResult<Option<u32>> {
        if !valid_id(id) {
            return Err(AppError::Validation("invalid session id".into()));
        }
        if self.sessions.lock().contains_key(id) {
            return Err(AppError::Conflict("session is already running".into()));
        }
        let mut cmd = CommandBuilder::new(&spec.program);
        cmd.args(&spec.args);
        cmd.cwd(&spec.cwd);
        cmd.env_clear();
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }
        let pty = native_pty_system()
            .openpty(pty_size(spec.cols, spec.rows))
            .map_err(|e| AppError::Process(format!("cannot open PTY: {e}")))?;
        let mut child = pty
            .slave
            .spawn_command(cmd)
            .map_err(|e| AppError::Process(format!("cannot start {}: {e}", spec.program)))?;
        drop(pty.slave);
        let pid = child.process_id();
        let reader = pty
            .master
            .try_clone_reader()
            .map_err(|e| AppError::Process(e.to_string()))?;
        let writer = pty
            .master
            .take_writer()
            .map_err(|e| AppError::Process(e.to_string()))?;
        let killer = child.clone_killer();
        let run = Arc::new(Pty {
            pid,
            writer: Mutex::new(writer),
            master: Mutex::new(Some(pty.master)),
            killer: Mutex::new(killer),
            output: Mutex::new(Output {
                scrollback: Vec::new(),
                subscribers: HashMap::new(),
            }),
            saw_output: AtomicBool::new(false),
            dirty: AtomicBool::new(false),
        });
        self.sessions.lock().insert(id.to_string(), run.clone());

        let short = &id[..8];
        {
            let run = run.clone();
            let handler = self.handler.lock().clone();
            let id = id.to_string();
            std::thread::Builder::new()
                .name(format!("pty-read-{short}"))
                .spawn(move || {
                    read_loop(reader, &run, || {
                        if let Some(h) = &handler {
                            h(BackendEvent::FirstOutput { id: id.clone() }, false);
                        }
                    })
                })?;
        }
        {
            let run = run.clone();
            let id = id.to_string();
            let me = self.me.clone();
            std::thread::Builder::new()
                .name(format!("pty-wait-{short}"))
                .spawn(move || {
                    let status = child.wait();
                    // Closing the master unblocks the reader on Windows (ConPTY keeps it open otherwise).
                    run.master.lock().take();
                    let code = status.as_ref().ok().map(|s| s.exit_code() as i64);
                    let success = status.as_ref().map(|s| s.success()).unwrap_or(false);
                    if let Some(me) = me.upgrade() {
                        me.sessions.lock().remove(&id);
                        if let Some(dir) = &me.scrollback_dir {
                            // Give the reader a moment to drain the last bytes.
                            std::thread::sleep(Duration::from_millis(100));
                            let data = run.output.lock().scrollback.clone();
                            if !data.is_empty() {
                                save_scrollback(dir, &id, &data);
                            }
                        }
                        me.emit(BackendEvent::Exited { id, code, success });
                    }
                })?;
        }
        Ok(pid)
    }

    fn write(&self, id: &str, data: &[u8]) -> AppResult<()> {
        let pty = self.get(id)?;
        let mut w = pty.writer.lock();
        w.write_all(data)
            .map_err(|e| AppError::Process(e.to_string()))?;
        w.flush().ok();
        Ok(())
    }

    fn resize(&self, id: &str, cols: u16, rows: u16) -> AppResult<()> {
        let pty = self.get(id)?;
        let guard = pty.master.lock();
        if let Some(m) = guard.as_ref() {
            m.resize(pty_size(cols, rows))
                .map_err(|e| AppError::Process(e.to_string()))?;
        }
        Ok(())
    }

    fn kill(&self, id: &str) -> AppResult<()> {
        let pty = self.get(id)?;
        if let Some(pid) = pty.pid {
            crate::session::process::kill_tree(pid);
        }
        let _ = pty.killer.lock().kill();
        Ok(())
    }

    fn attach(&self, id: &str, f: OutputFn) -> AppResult<u64> {
        let sub = self.next_sub.fetch_add(1, Ordering::Relaxed);
        self.attach_with(id, sub, f)?;
        Ok(sub)
    }

    fn detach(&self, id: &str, sub: u64) {
        if let Ok(pty) = self.get(id) {
            pty.output.lock().subscribers.remove(&sub);
        }
    }

    fn live(&self) -> Vec<LiveSession> {
        self.sessions
            .lock()
            .iter()
            .map(|(id, p)| LiveSession {
                id: id.clone(),
                pid: p.pid,
            })
            .collect()
    }
}

fn read_loop(mut reader: Box<dyn Read + Send>, run: &Pty, mut on_first: impl FnMut()) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let chunk = &buf[..n];
                {
                    let mut out = run.output.lock();
                    // Terminal queries must be answered exactly once: never replay them from scrollback.
                    let (replayable, queries) = strip_terminal_queries(chunk);
                    out.scrollback.extend_from_slice(&replayable);
                    if out.subscribers.is_empty() {
                        // No terminal view attached (ConPTY start-up handshake, an agent restored
                        // or resumed in the background): answer like the view would, otherwise the
                        // program waits for replies that never come (F17).
                        let mut w = run.writer.lock();
                        for reply in queries.iter().filter_map(TermQuery::default_reply) {
                            let _ = w.write_all(&reply);
                        }
                    }
                    if out.scrollback.len() > SCROLLBACK_CAP {
                        let excess = out.scrollback.len() - SCROLLBACK_CAP * 3 / 4;
                        // Cut at a line boundary to avoid replaying half an escape sequence.
                        let cut = out.scrollback[excess..]
                            .iter()
                            .position(|b| *b == b'\n')
                            .map(|p| excess + p + 1)
                            .unwrap_or(excess);
                        out.scrollback.drain(..cut);
                    }
                    for f in out.subscribers.values() {
                        f(chunk);
                    }
                }
                run.dirty.store(true, Ordering::Relaxed);
                if !run.saw_output.swap(true, Ordering::Relaxed) {
                    on_first();
                }
            }
        }
    }
}

/// A terminal *query* found in an agent's output (F17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TermQuery {
    /// `CSI 6n` / `CSI ?6n`: cursor position report.
    CursorPosition,
    /// `CSI 5n`: device status.
    Status,
    /// `CSI c` / `CSI 0c`: primary device attributes.
    PrimaryAttributes,
    /// `CSI >c` / `CSI >0c`: secondary device attributes.
    SecondaryAttributes,
    /// `CSI ? Ps $p` / `CSI Ps $p` (DECRQM): is this mode supported?
    Mode { private: bool, mode: u32 },
    /// Queries the terminal view does not answer either (OSC colours, XTVERSION, XTGETTCAP,
    /// kitty keyboard and graphics queries, `CSI =c`).
    Unanswered,
}

impl TermQuery {
    /// What DevCorePilot's terminal view (xterm.js) answers, sent by the session host while no
    /// view is attached: a terminal UI started in the background (restore, resume from the list)
    /// waits for these replies and would otherwise stay blank (finding F17). Modes are reported
    /// as not recognised, which makes the program fall back safely.
    pub fn default_reply(&self) -> Option<Vec<u8>> {
        match self {
            TermQuery::CursorPosition => Some(b"\x1b[1;1R".to_vec()),
            TermQuery::Status => Some(b"\x1b[0n".to_vec()),
            TermQuery::PrimaryAttributes => Some(b"\x1b[?1;2c".to_vec()),
            TermQuery::SecondaryAttributes => Some(b"\x1b[>0;276;0c".to_vec()),
            TermQuery::Mode { private, mode } => {
                Some(format!("\x1b[{}{mode};0$y", if *private { "?" } else { "" }).into_bytes())
            }
            TermQuery::Unanswered => None,
        }
    }
}

/// Remove terminal *queries* from output kept for replay: they must be answered exactly once
/// (a view opened later would answer them again, and its replies would reach the program as
/// typed input). Returns the filtered bytes and the queries found, in order.
pub fn strip_terminal_queries(input: &[u8]) -> (Vec<u8>, Vec<TermQuery>) {
    let mut out = Vec::with_capacity(input.len());
    let mut queries = Vec::new();
    let mut i = 0;
    while i < input.len() {
        if input[i] == 0x1b
            && i + 1 < input.len()
            && let Some((len, q)) = parse_query(&input[i..])
        {
            queries.push(q);
            i += len;
            continue;
        }
        out.push(input[i]);
        i += 1;
    }
    (out, queries)
}

/// Recognises one query at the start of `rest` (which starts with ESC); returns its length.
fn parse_query(rest: &[u8]) -> Option<(usize, TermQuery)> {
    match rest.get(1)? {
        b'[' => {
            // CSI [prefix] [params] [intermediate] final
            let mut j = 2;
            let prefix = match rest.get(j) {
                Some(c @ (b'?' | b'>' | b'=')) => {
                    j += 1;
                    Some(*c)
                }
                _ => None,
            };
            let digits_start = j;
            while rest
                .get(j)
                .is_some_and(|c| c.is_ascii_digit() || *c == b';')
            {
                j += 1;
                if j - digits_start > 16 {
                    return None;
                }
            }
            let params = std::str::from_utf8(&rest[digits_start..j]).ok()?;
            let intermediate = rest.get(j).filter(|c| **c == b'$').copied();
            if intermediate.is_some() {
                j += 1;
            }
            let fin = *rest.get(j)?;
            let len = j + 1;
            let q = match (prefix, params, intermediate, fin) {
                (None | Some(b'?'), "6", None, b'n') => TermQuery::CursorPosition,
                (None, "5", None, b'n') => TermQuery::Status,
                (None, "" | "0", None, b'c') => TermQuery::PrimaryAttributes,
                (Some(b'>'), "" | "0", None, b'c') => TermQuery::SecondaryAttributes,
                (Some(b'='), "" | "0", None, b'c') => TermQuery::Unanswered,
                (p @ (None | Some(b'?')), m, Some(b'$'), b'p')
                    if !m.is_empty() && !m.contains(';') =>
                {
                    TermQuery::Mode {
                        private: p.is_some(),
                        mode: m.parse().ok()?,
                    }
                }
                (Some(b'>'), "" | "0", None, b'q') => TermQuery::Unanswered, // XTVERSION
                (Some(b'?'), "", None, b'u') => TermQuery::Unanswered,       // kitty keyboard
                _ => return None,
            };
            Some((len, q))
        }
        b']' => {
            // OSC 4/10/11/12 colour queries: ESC ] Ps ; ? (BEL | ESC \)
            let (end, term) = string_end(rest, 64)?;
            rest[2..end]
                .ends_with(b";?")
                .then_some((end + term, TermQuery::Unanswered))
        }
        b'P' => {
            // XTGETTCAP: DCS + q Pt ST
            if !rest[2..].starts_with(b"+q") {
                return None;
            }
            let (end, term) = string_end(rest, 512)?;
            Some((end + term, TermQuery::Unanswered))
        }
        b'_' => {
            // kitty graphics query: APC G … a=q … ST
            if rest.get(2) != Some(&b'G') {
                return None;
            }
            let (end, term) = string_end(rest, 4096)?;
            let body = &rest[3..end];
            let control = body.split(|c| *c == b';').next().unwrap_or(&[]);
            control
                .split(|c| *c == b',')
                .any(|kv| kv == b"a=q")
                .then_some((end + term, TermQuery::Unanswered))
        }
        _ => None,
    }
}

/// End of a string sequence (BEL or ST) within `max` bytes: (index, terminator length).
fn string_end(rest: &[u8], max: usize) -> Option<(usize, usize)> {
    let limit = rest.len().min(max);
    (2..limit).find_map(|k| match rest[k] {
        0x07 => Some((k, 1)),
        0x1b if rest.get(k + 1) == Some(&b'\\') => Some((k, 2)),
        _ => None,
    })
}

#[cfg(test)]
mod tests;
