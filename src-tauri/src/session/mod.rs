//! Provider-agnostic session manager: owns PTYs, child processes, scrollback and status.

pub mod process;

use crate::db::Database;
use crate::db::repo::{self, NewSession, SessionRecord};
use crate::error::{AppError, AppResult};
use crate::hooks::HookMessage;
use crate::providers::{
    self, AgentSignal, HookEndpoint, LaunchContext, LaunchMode, NotifyKind, ProviderId,
    SessionState, codex, detect,
};
use parking_lot::Mutex;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

/// Scrollback kept per session for re-attaching views (bytes).
const SCROLLBACK_CAP: usize = 4 * 1024 * 1024;

/// Runtime markers set by a *parent* Claude Code session (e.g. when DevCorePilot itself was
/// started from a Claude Code terminal). Inherited, they make an agent behave as a child session
/// (Claude disables transcript saving, which breaks resume). Agents launched by DevCorePilot are
/// independent top-level sessions, so these markers are removed. User configuration variables
/// (CLAUDE_CONFIG_DIR, ANTHROPIC_*, OPENAI_*, CODEX_HOME…) are preserved.
pub const PARENT_SESSION_MARKERS: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_BRIDGE_SESSION_ID",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_CHILD_NOTES_DIR",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_SSE_PORT",
    "CLAUDE_PID",
];

pub type OutputFn = Box<dyn Fn(&[u8]) + Send + Sync>;

/// Side effects of the session manager towards the UI / OS. Implemented by the Tauri layer.
pub trait SessionSink: Send + Sync {
    fn session_updated(&self, rec: &SessionRecord);
    fn notify(&self, kind: NotificationKind, title: &str, body: &str);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationKind {
    NeedsInput,
    TurnComplete,
    TurnFailed,
    SessionFinished,
    SessionFailed,
}

struct Output {
    scrollback: Vec<u8>,
    subscribers: HashMap<u64, OutputFn>,
}

struct Running {
    provider: ProviderId,
    name: String,
    cwd: PathBuf,
    pid: Option<u32>,
    writer: Mutex<Box<dyn Write + Send>>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    output: Mutex<Output>,
    state: Mutex<(SessionState, bool /* measured */)>,
    /// A documented provider event has been received for this run.
    events_seen: AtomicBool,
    stop_requested: AtomicBool,
    saw_output: AtomicBool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSessionRequest {
    pub provider: String,
    pub project_id: Option<String>,
    pub cwd: Option<String>,
    pub name: Option<String>,
    pub worktree_path: Option<String>,
    pub initial_prompt: Option<String>,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
}

pub struct SessionManager {
    db: Arc<Database>,
    sink: Arc<dyn SessionSink>,
    hook: Option<HookEndpoint>,
    data_dir: PathBuf,
    running: Mutex<HashMap<String, Arc<Running>>>,
    next_sub: AtomicU64,
}

impl SessionManager {
    pub fn new(
        db: Arc<Database>,
        sink: Arc<dyn SessionSink>,
        hook: Option<HookEndpoint>,
        data_dir: PathBuf,
    ) -> Arc<Self> {
        Arc::new(Self {
            db,
            sink,
            hook,
            data_dir,
            running: Mutex::new(HashMap::new()),
            next_sub: AtomicU64::new(1),
        })
    }

    pub fn is_running(&self, id: &str) -> bool {
        self.running.lock().contains_key(id)
    }

    pub fn running_ids(&self) -> Vec<String> {
        self.running.lock().keys().cloned().collect()
    }

    fn get(&self, id: &str) -> AppResult<Arc<Running>> {
        self.running
            .lock()
            .get(id)
            .cloned()
            .ok_or_else(|| AppError::Conflict("session is not running".into()))
    }

    // ───────────── creation / resume ─────────────

    pub fn create(self: &Arc<Self>, req: CreateSessionRequest) -> AppResult<SessionRecord> {
        let provider = ProviderId::parse(&req.provider)
            .ok_or_else(|| AppError::Validation(format!("unknown provider: {}", req.provider)))?;
        let (project, cwd) = match (&req.project_id, &req.cwd) {
            (Some(pid), cwd) => {
                let p = self.db.with(|c| repo::project_get(c, pid))?;
                let dir = cwd
                    .clone()
                    .or(req.worktree_path.clone())
                    .unwrap_or_else(|| p.path.clone());
                (Some(p), dir)
            }
            (None, Some(cwd)) => (None, cwd.clone()),
            (None, None) => {
                return Err(AppError::Validation(
                    "a project or a working directory is required".into(),
                ));
            }
        };
        let cwd = validate_dir(&cwd)?;
        if req
            .initial_prompt
            .as_ref()
            .is_some_and(|p| p.len() > 20_000)
        {
            return Err(AppError::Validation(
                "the initial prompt is too long to pass on the command line; queue it instead"
                    .into(),
            ));
        }
        let name = req
            .name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(|n| n.chars().take(200).collect::<String>())
            .unwrap_or_else(|| default_name(provider, project.as_ref().map(|p| p.name.as_str())));
        let id = uuid::Uuid::new_v4().to_string();
        let rec = self.db.with(|c| {
            if let Some(p) = &project {
                repo::project_touch(c, &p.id)?;
            }
            repo::session_insert(
                c,
                &NewSession {
                    id: &id,
                    project_id: project.as_ref().map(|p| p.id.as_str()),
                    provider: provider.as_str(),
                    name: &name,
                    cwd: &cwd.to_string_lossy(),
                    provider_session_id: None,
                    worktree_path: req.worktree_path.as_deref(),
                },
            )
        })?;
        match self.spawn(
            &rec,
            LaunchMode::New,
            size(req.cols, req.rows),
            req.initial_prompt.as_deref(),
        ) {
            Ok(r) => Ok(r),
            Err(e) => {
                self.db.with(|c| {
                    repo::session_mark_ended(c, &id, None, "failed")?;
                    repo::event_insert(c, &id, "spawn_failed", Some(&e.to_string()))
                })?;
                self.emit(&id);
                Err(e)
            }
        }
    }

    /// Relaunch a stopped session through the provider's documented resume mechanism.
    pub fn resume(
        self: &Arc<Self>,
        id: &str,
        cols: Option<u16>,
        rows: Option<u16>,
    ) -> AppResult<SessionRecord> {
        if self.is_running(id) {
            return Err(AppError::Conflict("session is already running".into()));
        }
        let rec = self.db.with(|c| repo::session_get(c, id))?;
        if let Some(pid) = rec.pid
            && process::is_alive(pid as u32)
        {
            return Err(AppError::Conflict(format!(
                "an orphaned process (PID {pid}) may still own this session; terminate it first"
            )));
        }
        let provider = ProviderId::parse(&rec.provider)
            .ok_or_else(|| AppError::Validation("unknown provider".into()))?;
        if !providers::provider(provider).info().capabilities.resume {
            return Err(AppError::Provider(
                "this provider does not support resume".into(),
            ));
        }
        let psid = rec.provider_session_id.clone().ok_or_else(|| {
            AppError::Provider(
                "the provider session id is unknown, so this session can only be inspected".into(),
            )
        })?;
        validate_dir(&rec.cwd)?;
        self.db
            .with(|c| repo::event_insert(c, id, "resume_requested", None))?;
        self.spawn(&rec, LaunchMode::Resume(psid), size(cols, rows), None)
    }

    fn spawn(
        self: &Arc<Self>,
        rec: &SessionRecord,
        mode: LaunchMode,
        size: PtySize,
        initial_prompt: Option<&str>,
    ) -> AppResult<SessionRecord> {
        let provider = ProviderId::parse(&rec.provider)
            .ok_or_else(|| AppError::Validation("unknown provider".into()))?;
        let adapter = providers::provider(provider);
        let cfg = self
            .db
            .with(|c| repo::provider_config_get(c, provider.as_str()))?;
        if !cfg.enabled {
            return Err(AppError::Provider(format!(
                "{} is disabled in settings",
                adapter.info().display_name
            )));
        }
        let (exe, _) =
            detect::resolve_executable(adapter.info().executable_name, cfg.custom_path.as_deref())
                .map_err(AppError::Provider)?;
        let spec = adapter.build_launch(&LaunchContext {
            session_id: &rec.id,
            executable: exe,
            cwd: PathBuf::from(&rec.cwd),
            name: &rec.name,
            mode: mode.clone(),
            hook: self.hook.as_ref(),
            data_dir: self.data_dir.clone(),
            extra_args: &cfg.extra_args,
            initial_prompt,
        })?;

        let (program, prefix) = detect::spawn_target(&spec.program);
        let mut cmd = CommandBuilder::new(&program);
        cmd.args(prefix.iter().chain(spec.args.iter()));
        cmd.cwd(&rec.cwd);
        for k in PARENT_SESSION_MARKERS {
            cmd.env_remove(k);
        }
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }
        if !cfg!(windows) {
            cmd.env("TERM", "xterm-256color");
            cmd.env("COLORTERM", "truecolor");
        }

        let pty = native_pty_system()
            .openpty(size)
            .map_err(|e| AppError::Process(format!("cannot open PTY: {e}")))?;
        let mut child = pty
            .slave
            .spawn_command(cmd)
            .map_err(|e| AppError::Process(format!("cannot start {}: {e}", program.display())))?;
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

        let running = Arc::new(Running {
            provider,
            name: rec.name.clone(),
            cwd: PathBuf::from(&rec.cwd),
            pid,
            writer: Mutex::new(writer),
            master: Mutex::new(Some(pty.master)),
            killer: Mutex::new(killer),
            output: Mutex::new(Output {
                scrollback: Vec::new(),
                subscribers: HashMap::new(),
            }),
            state: Mutex::new((SessionState::Starting, true)),
            events_seen: AtomicBool::new(false),
            stop_requested: AtomicBool::new(false),
            saw_output: AtomicBool::new(false),
        });
        self.running.lock().insert(rec.id.clone(), running.clone());

        let resumed = matches!(mode, LaunchMode::Resume(_));
        self.db.with(|c| {
            repo::session_mark_started(c, &rec.id, pid)?;
            repo::session_set_status(c, &rec.id, "starting", "measured", None)?;
            if let Some(psid) = &spec.provider_session_id {
                repo::session_set_provider_id(c, &rec.id, psid)?;
            }
            repo::event_insert(
                c,
                &rec.id,
                if resumed { "resumed" } else { "started" },
                Some(&format!(
                    "{} (pid {})",
                    program.display(),
                    pid.map(|p| p.to_string()).unwrap_or("?".into())
                )),
            )
        })?;

        // Reader thread: PTY → scrollback + subscribers.
        {
            let me = Arc::downgrade(self);
            let id = rec.id.clone();
            let run = running.clone();
            std::thread::Builder::new()
                .name(format!("pty-read-{}", &id[..8]))
                .spawn(move || {
                    read_loop(reader, &run, |first| {
                        if first && let Some(m) = me.upgrade() {
                            m.on_first_output(&id);
                        }
                    });
                })?;
        }
        // Waiter thread: exit status → DB, notifications.
        {
            let me = Arc::downgrade(self);
            let id = rec.id.clone();
            let run = running.clone();
            std::thread::Builder::new()
                .name(format!("pty-wait-{}", &rec.id[..8]))
                .spawn(move || {
                    let status = child.wait();
                    // Closing the master unblocks the reader on Windows (ConPTY keeps it open otherwise).
                    run.master.lock().take();
                    if let Some(m) = me.upgrade() {
                        let code = status.as_ref().ok().map(|s| s.exit_code() as i64);
                        let ok = status.as_ref().map(|s| s.success()).unwrap_or(false);
                        m.on_exit(&id, &run, code, ok);
                    }
                })?;
        }
        // Codex cannot pre-assign ids: discover it (notify thread-id or observed rollout file).
        if provider == ProviderId::Codex && spec.provider_session_id.is_none() {
            self.spawn_codex_id_discovery(rec.id.clone(), PathBuf::from(&rec.cwd));
        }
        self.emit(&rec.id);
        self.db.with(|c| repo::session_get(c, &rec.id))
    }

    fn spawn_codex_id_discovery(self: &Arc<Self>, id: String, cwd: PathBuf) {
        let Some(root) = codex::codex_home().map(|h| h.join("sessions")) else {
            return;
        };
        let me = Arc::downgrade(self);
        let since = SystemTime::now() - Duration::from_secs(2);
        let _ = std::thread::Builder::new()
            .name("codex-id".into())
            .spawn(move || {
                let mut delay = Duration::from_millis(1000);
                loop {
                    std::thread::sleep(delay);
                    delay = (delay * 3 / 2).min(Duration::from_secs(10));
                    let Some(m) = me.upgrade() else { return };
                    if !m.is_running(&id) {
                        return;
                    }
                    let Ok((current, known)) = m.db.with(|c| {
                        let cur = repo::session_get(c, &id)?.provider_session_id;
                        let all = repo::session_list(
                            c,
                            &repo::SessionFilter {
                                provider: Some("codex".into()),
                                include_archived: Some(true),
                                limit: Some(5000),
                                ..Default::default()
                            },
                        )?;
                        Ok((
                            cur,
                            all.into_iter()
                                .filter_map(|s| s.provider_session_id)
                                .collect::<HashSet<_>>(),
                        ))
                    }) else {
                        return;
                    };
                    if current.is_some() {
                        return;
                    }
                    if let Some(found) = codex::find_new_rollout(&root, &cwd, since, &known) {
                        let _ = m.db.with(|c| {
                            repo::session_set_provider_id(c, &id, &found)?;
                            repo::event_insert(
                                c,
                                &id,
                                "provider_session_id",
                                Some(&format!("{found} (observed from rollout file)")),
                            )
                        });
                        m.emit(&id);
                        return;
                    }
                }
            });
    }

    // ───────────── I/O ─────────────

    pub fn write(&self, id: &str, data: &[u8]) -> AppResult<()> {
        let run = self.get(id)?;
        run.writer
            .lock()
            .write_all(data)
            .map_err(|e| AppError::Process(e.to_string()))?;
        // Without a documented event source, Enter is our only (estimated) signal of activity.
        if data.contains(&b'\r') && !run.events_seen.load(Ordering::Relaxed) {
            let (state, _) = *run.state.lock();
            if matches!(
                state,
                SessionState::Ready | SessionState::Unknown | SessionState::Starting
            ) {
                self.set_state(id, &run, SessionState::Working, false, None);
            }
        }
        Ok(())
    }

    /// Submit a prompt only when the agent is measurably ready (TD-012).
    pub fn submit_prompt(&self, id: &str, text: &str) -> AppResult<()> {
        let run = self.get(id)?;
        let (state, measured) = *run.state.lock();
        if !(state == SessionState::Ready && measured) {
            return Err(AppError::Conflict(
                "the agent is not in a verified ready state; the prompt was not sent".into(),
            ));
        }
        let mut payload = Vec::with_capacity(text.len() + 16);
        // Bracketed paste keeps multi-line prompts intact and avoids premature submission.
        payload.extend_from_slice(b"\x1b[200~");
        payload.extend_from_slice(text.replace("\r\n", "\n").as_bytes());
        payload.extend_from_slice(b"\x1b[201~");
        {
            let mut w = run.writer.lock();
            w.write_all(&payload)
                .map_err(|e| AppError::Process(e.to_string()))?;
            w.flush().ok();
        }
        std::thread::sleep(Duration::from_millis(120));
        run.writer
            .lock()
            .write_all(b"\r")
            .map_err(|e| AppError::Process(e.to_string()))?;
        self.set_state(id, &run, SessionState::Working, false, None);
        Ok(())
    }

    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> AppResult<()> {
        let run = self.get(id)?;
        let guard = run.master.lock();
        if let Some(m) = guard.as_ref() {
            m.resize(size(Some(cols), Some(rows)))
                .map_err(|e| AppError::Process(e.to_string()))?;
        }
        Ok(())
    }

    /// Subscribe to output. The scrollback is replayed first, atomically with registration.
    pub fn attach(&self, id: &str, f: OutputFn) -> AppResult<u64> {
        let run = self.get(id)?;
        let sub = self.next_sub.fetch_add(1, Ordering::Relaxed);
        let mut out = run.output.lock();
        if !out.scrollback.is_empty() {
            f(&out.scrollback);
        }
        out.subscribers.insert(sub, f);
        Ok(sub)
    }

    pub fn detach(&self, id: &str, sub: u64) {
        if let Ok(run) = self.get(id) {
            run.output.lock().subscribers.remove(&sub);
        }
    }

    // ───────────── stop ─────────────

    pub fn stop(&self, id: &str) -> AppResult<()> {
        let run = self.get(id)?;
        run.stop_requested.store(true, Ordering::SeqCst);
        self.db
            .with(|c| repo::event_insert(c, id, "stop_requested", None))?;
        if let Some(pid) = run.pid {
            process::kill_tree(pid);
        }
        let _ = run.killer.lock().kill();
        Ok(())
    }

    pub fn stop_all(&self) -> usize {
        let ids = self.running_ids();
        for id in &ids {
            let _ = self.stop(id);
        }
        ids.len()
    }

    /// Terminate an orphaned process left by a previous crash (PID recorded in DB).
    pub fn kill_orphan(&self, id: &str) -> AppResult<()> {
        if self.is_running(id) {
            return Err(AppError::Conflict(
                "session is owned by this instance; use Stop".into(),
            ));
        }
        let rec = self.db.with(|c| repo::session_get(c, id))?;
        let pid = rec
            .pid
            .ok_or_else(|| AppError::NotFound("no process recorded".into()))?
            as u32;
        if process::is_alive(pid) && process::looks_like_agent(pid) {
            process::kill_tree(pid);
        }
        self.db.with(|c| {
            repo::session_mark_ended(c, id, None, "stopped")?;
            repo::event_insert(c, id, "orphan_terminated", Some(&pid.to_string()))
        })?;
        self.emit(id);
        Ok(())
    }

    // ───────────── events ─────────────

    pub fn handle_hook(&self, msg: HookMessage) {
        let Ok(run) = self.get(&msg.session) else {
            log::debug!("hook for unknown or finished session ignored");
            return;
        };
        let adapter = providers::provider(run.provider);
        let Some(sig) = adapter.interpret_event(&msg.payload) else {
            return;
        };
        let known = self
            .db
            .with(|c| repo::session_get(c, &msg.session))
            .ok()
            .and_then(|r| r.provider_session_id);
        if !adapter.belongs_to_session(&sig, known.as_deref(), &run.cwd) {
            let _ = self.db.with(|c| {
                repo::event_insert(
                    c,
                    &msg.session,
                    &format!("auxiliary:{}", sig.event_name),
                    sig.provider_session_id.as_deref(),
                )
            });
            return;
        }
        self.apply_signal(&msg.session, &run, sig);
    }

    fn apply_signal(&self, id: &str, run: &Arc<Running>, sig: AgentSignal) {
        run.events_seen.store(true, Ordering::Relaxed);
        let _ = self.db.with(|c| {
            if let Some(psid) = &sig.provider_session_id {
                repo::session_set_provider_id(c, id, psid)?;
            }
            repo::event_insert(
                c,
                id,
                &format!("agent:{}", sig.event_name),
                sig.message.as_deref(),
            )
        });
        if let Some(state) = sig.state {
            self.set_state(id, run, state, true, sig.message.as_deref());
        } else {
            self.emit(id);
        }
        if let Some(n) = sig.notify {
            let display = providers::provider(run.provider).info().display_name;
            let title = format!("{display} · {}", run.name);
            let (kind, body) = match n {
                NotifyKind::NeedsInput => (
                    NotificationKind::NeedsInput,
                    sig.message
                        .clone()
                        .unwrap_or_else(|| "The agent needs your input".into()),
                ),
                NotifyKind::TurnComplete => (
                    NotificationKind::TurnComplete,
                    sig.message
                        .as_deref()
                        .map(|m| repo::truncate(m, 180))
                        .unwrap_or_else(|| "Task complete".into()),
                ),
                NotifyKind::TurnFailed => (
                    NotificationKind::TurnFailed,
                    sig.message
                        .clone()
                        .unwrap_or_else(|| "The turn failed".into()),
                ),
            };
            self.sink.notify(kind, &title, &body);
        }
    }

    fn set_state(
        &self,
        id: &str,
        run: &Running,
        state: SessionState,
        measured: bool,
        message: Option<&str>,
    ) {
        {
            let mut s = run.state.lock();
            // Never let an estimate override a fresher measured state of the same value.
            *s = (state, measured);
        }
        let msg = message.map(|m| repo::truncate(m, 500));
        let _ = self.db.with(|c| {
            repo::session_set_status(
                c,
                id,
                state.as_str(),
                if measured { "measured" } else { "estimated" },
                msg.as_deref(),
            )
        });
        self.emit(id);
    }

    fn on_first_output(&self, id: &str) {
        let Ok(run) = self.get(id) else { return };
        let (state, _) = *run.state.lock();
        if state == SessionState::Starting && !run.events_seen.load(Ordering::Relaxed) {
            // The process is alive and rendering; its exact state is not yet reported.
            self.set_state(id, &run, SessionState::Unknown, false, None);
        }
    }

    fn on_exit(&self, id: &str, run: &Arc<Running>, code: Option<i64>, ok: bool) {
        self.running.lock().remove(id);
        let stopped_by_user = run.stop_requested.load(Ordering::SeqCst);
        let status = if ok || stopped_by_user {
            "stopped"
        } else {
            "failed"
        };
        let _ = self.db.with(|c| {
            repo::session_mark_ended(c, id, code, status)?;
            repo::event_insert(
                c,
                id,
                "exited",
                Some(&format!(
                    "exit code {}",
                    code.map(|c| c.to_string()).unwrap_or("?".into())
                )),
            )
        });
        self.emit(id);
        let display = providers::provider(run.provider).info().display_name;
        let title = format!("{display} · {}", run.name);
        if status == "failed" {
            self.sink.notify(
                NotificationKind::SessionFailed,
                &title,
                &format!("The process exited with code {}", code.unwrap_or(-1)),
            );
        } else if !stopped_by_user {
            self.sink
                .notify(NotificationKind::SessionFinished, &title, "Session ended");
        }
        let _ = &run.cwd;
    }

    fn emit(&self, id: &str) {
        if let Ok(rec) = self.db.with(|c| repo::session_get(c, id)) {
            self.sink.session_updated(&rec);
        }
    }

    // ───────────── recovery ─────────────

    /// Reconcile sessions the DB believes are alive after an app restart or crash.
    /// Returns (orphans, recovered).
    pub fn reconcile_on_startup(&self) -> AppResult<(usize, usize)> {
        let live = self.db.with(repo::sessions_marked_live)?;
        let (mut orphans, mut recovered) = (0, 0);
        for s in live {
            if self.is_running(&s.id) {
                continue;
            }
            let alive = s.pid.is_some_and(|p| {
                process::is_alive(p as u32) && process::looks_like_agent(p as u32)
            });
            self.db.with(|c| {
                if alive {
                    orphans += 1;
                    repo::session_set_status(c, &s.id, "unknown", "estimated", None)?;
                    repo::event_insert(
                        c,
                        &s.id,
                        "orphan_detected",
                        Some(&format!("pid {}", s.pid.unwrap_or_default())),
                    )
                } else {
                    recovered += 1;
                    repo::session_mark_ended(c, &s.id, None, "stopped")?;
                    repo::event_insert(c, &s.id, "recovered_after_restart", None)
                }
            })?;
        }
        Ok((orphans, recovered))
    }
}

fn read_loop(mut reader: Box<dyn Read + Send>, run: &Running, mut on_chunk: impl FnMut(bool)) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let chunk = &buf[..n];
                {
                    let mut out = run.output.lock();
                    // Terminal queries must be answered exactly once: never replay them from scrollback.
                    let (replayable, asks_cursor) = strip_terminal_queries(chunk);
                    out.scrollback.extend_from_slice(&replayable);
                    if asks_cursor && out.subscribers.is_empty() {
                        // No terminal view attached (e.g. ConPTY start-up handshake): answer for it,
                        // otherwise the child blocks until a view attaches.
                        let _ = run.writer.lock().write_all(b"\x1b[1;1R");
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
                let first = !run.saw_output.swap(true, Ordering::Relaxed);
                on_chunk(first);
            }
        }
    }
}

/// Remove terminal *queries* (cursor position report, device attributes, OSC color queries)
/// from output kept for replay. Returns the filtered bytes and whether a cursor position
/// report (`CSI 6n`) was requested.
pub(crate) fn strip_terminal_queries(input: &[u8]) -> (Vec<u8>, bool) {
    let mut out = Vec::with_capacity(input.len());
    let mut asks_cursor = false;
    let mut i = 0;
    while i < input.len() {
        if input[i] == 0x1b && i + 1 < input.len() {
            let rest = &input[i..];
            if rest.starts_with(b"\x1b[6n") || rest.starts_with(b"\x1b[?6n") {
                asks_cursor = true;
                i += if rest[2] == b'?' { 5 } else { 4 };
                continue;
            }
            // Device attributes: CSI c, CSI 0c, CSI >c, CSI >0c, CSI =c
            if rest[1] == b'[' {
                let mut j = 2;
                if j < rest.len() && matches!(rest[j], b'>' | b'=') {
                    j += 1;
                }
                if j < rest.len() && rest[j] == b'0' {
                    j += 1;
                }
                if j < rest.len() && rest[j] == b'c' {
                    i += j + 1;
                    continue;
                }
            }
            // OSC 4/10/11/12 color queries: ESC ] Ps ; ? (BEL | ESC \)
            if rest[1] == b']'
                && let Some(end) = rest
                    .iter()
                    .position(|b| *b == 0x07)
                    .map(|p| (p, 1))
                    .or_else(|| rest.windows(2).position(|w| w == b"\x1b\\").map(|p| (p, 2)))
            {
                let body = &rest[2..end.0];
                if body.ends_with(b";?") && end.0 < 64 {
                    i += end.0 + end.1;
                    continue;
                }
            }
        }
        out.push(input[i]);
        i += 1;
    }
    (out, asks_cursor)
}

fn size(cols: Option<u16>, rows: Option<u16>) -> PtySize {
    PtySize {
        cols: cols.unwrap_or(120).clamp(20, 1000),
        rows: rows.unwrap_or(32).clamp(5, 500),
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn validate_dir(p: &str) -> AppResult<PathBuf> {
    let path = Path::new(p);
    if !path.is_absolute() {
        return Err(AppError::Validation(
            "working directory must be an absolute path".into(),
        ));
    }
    if !path.is_dir() {
        return Err(AppError::Validation(format!(
            "working directory does not exist: {p}"
        )));
    }
    Ok(path.to_path_buf())
}

fn default_name(provider: ProviderId, project: Option<&str>) -> String {
    let p = providers::provider(provider).info().display_name;
    let ts = chrono::Local::now().format("%b %d %H:%M");
    match project {
        Some(n) => format!("{p} · {n} · {ts}"),
        None => format!("{p} · {ts}"),
    }
}

#[cfg(test)]
mod tests;
