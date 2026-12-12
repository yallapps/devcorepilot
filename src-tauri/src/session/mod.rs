//! Provider-agnostic session manager: session lifecycle, status and DB. PTYs are owned by a
//! [`PtyBackend`] (in-process, or the detached host so sessions survive the UI — TD-007).

pub mod process;

use crate::db::Database;
use crate::db::repo::{self, NewSession, SessionRecord};
use crate::error::{AppError, AppResult};
use crate::hooks::HookMessage;
use crate::providers::{
    self, AgentSignal, HookEndpoint, LaunchContext, LaunchMode, NotifyKind, ProviderId,
    SessionState, codex, detect,
};
pub use crate::pty::OutputFn;
#[cfg(test)]
use crate::pty::strip_terminal_queries;
use crate::pty::{BackendEvent, BackendKind, PtyBackend, SpawnSpec};
use parking_lot::{Mutex, RwLock};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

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

/// Side effects of the session manager towards the UI / OS. Implemented by the Tauri layer.
pub trait SessionSink: Send + Sync {
    fn session_updated(&self, rec: &SessionRecord);
    fn notify(&self, kind: NotificationKind, title: &str, body: &str);
    /// Same, about one session (lets the UI open it when the notification is clicked).
    fn notify_session(&self, kind: NotificationKind, _session_id: &str, title: &str, body: &str) {
        self.notify(kind, title, body);
    }
    /// The PTY backend was replaced (host reconnection): terminal views must re-attach.
    fn backend_changed(&self) {}
    /// New usage or quota data was recorded (measured, from the provider).
    fn usage_updated(&self) {}
    /// A session process ended (for follow-up work such as the opt-in AI memory summary).
    fn session_ended(&self, _rec: &SessionRecord) {}
    /// The subagents running for a session changed (their types, e.g. "Explore").
    fn subagents_changed(&self, _session_id: &str, _agents: &[String]) {}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationKind {
    NeedsInput,
    TurnComplete,
    TurnFailed,
    SessionFinished,
    SessionFailed,
    /// The conversation's context is nearly full (Claude Code status line, measured).
    ContextHigh,
}

struct Running {
    provider: ProviderId,
    name: String,
    cwd: PathBuf,
    state: Mutex<(SessionState, bool /* measured */)>,
    /// A documented provider event has been received for this run.
    events_seen: AtomicBool,
    stop_requested: AtomicBool,
    /// The context warning was given for this run (given again after the context went down).
    ctx_warned: AtomicBool,
    /// Subagents running for this session: id → type (documented Subagent hooks).
    subagents: Mutex<HashMap<String, String>>,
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
    /// Offer the AI memory of this project to the new session (default: yes, when enabled).
    #[serde(default)]
    pub include_memory: Option<bool>,
    /// Shell id for a terminal session (provider `shell`, see `providers::shell::available`).
    #[serde(default)]
    pub shell: Option<String>,
    /// Claude Code options for this session (model, effort, permission mode, extra folders).
    #[serde(default)]
    pub launch: Option<providers::LaunchOptions>,
}

/// Produces a replacement backend after the detached host connection was lost.
pub type Reconnector = Box<dyn Fn() -> Option<Arc<dyn PtyBackend>> + Send + Sync>;
pub type HostProbe = Box<dyn Fn() -> bool + Send + Sync>;
/// (item id, body, reply text, offered at).
type Delivery = (String, String, String, std::time::Instant);
/// The Stop event of a turn end is reported right after its reply was written to the relay.
const OFFER_SETTLES_WITHIN: Duration = Duration::from_secs(15);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequest {
    pub provider: String,
    pub provider_session_id: String,
    pub cwd: String,
    pub name: Option<String>,
    /// Copy the conversation instead of continuing it.
    #[serde(default)]
    pub fork: bool,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
}

pub struct SessionManager {
    db: Arc<Database>,
    sink: Arc<dyn SessionSink>,
    backend: RwLock<Arc<dyn PtyBackend>>,
    hook: RwLock<Option<HookEndpoint>>,
    reconnector: Mutex<Option<Reconnector>>,
    last_reconnect: Mutex<Option<std::time::Instant>>,
    /// Minimum time between two reconnection attempts (30 s; shorter in tests).
    reconnect_window: Mutex<Duration>,
    /// A reconnection is already planned for when the window has passed.
    reconnect_planned: AtomicBool,
    /// Whether the session host process still runs (it may have been taken by another window).
    host_probe: Mutex<Option<HostProbe>>,
    /// Reset time of the quota window already notified as over the ceiling.
    quota_alerted: Mutex<Option<i64>>,
    data_dir: PathBuf,
    running: Mutex<HashMap<String, Arc<Running>>>,
    /// Where secret values are read at launch (OS keychain; replaceable in tests).
    secret_store: RwLock<Arc<dyn crate::secrets::SecretStore>>,
    /// Queued prompt offered at a turn end, per session: (item id, body, reply text, when).
    deliveries: Mutex<HashMap<String, Delivery>>,
}

impl SessionManager {
    pub fn new(
        db: Arc<Database>,
        sink: Arc<dyn SessionSink>,
        backend: Arc<dyn PtyBackend>,
        data_dir: PathBuf,
    ) -> Arc<Self> {
        let me = Arc::new(Self {
            db,
            sink,
            hook: RwLock::new(backend.hook_endpoint()),
            backend: RwLock::new(backend.clone()),
            reconnector: Mutex::new(None),
            last_reconnect: Mutex::new(None),
            reconnect_window: Mutex::new(Duration::from_secs(30)),
            reconnect_planned: AtomicBool::new(false),
            host_probe: Mutex::new(None),
            quota_alerted: Mutex::new(None),
            data_dir,
            running: Mutex::new(HashMap::new()),
            secret_store: RwLock::new(Arc::new(crate::secrets::OsKeychain)),
            deliveries: Mutex::new(HashMap::new()),
        });
        me.install(backend);
        me
    }

    pub fn secret_store(&self) -> Arc<dyn crate::secrets::SecretStore> {
        self.secret_store.read().clone()
    }

    pub fn set_secret_store(&self, store: Arc<dyn crate::secrets::SecretStore>) {
        *self.secret_store.write() = store;
    }

    /// Use `backend` from now on: adopt its live sessions, then receive its events.
    fn install(self: &Arc<Self>, backend: Arc<dyn PtyBackend>) {
        *self.hook.write() = backend.hook_endpoint();
        *self.backend.write() = backend.clone();
        // Adopt the host's live sessions *before* receiving events: replayed events (hooks and
        // exits that happened while no UI was connected) must find their session.
        let adopted = self.adopt_live();
        if adopted > 0 {
            log::info!("re-attached {adopted} session(s) kept running by the session host");
        }
        let weak = Arc::downgrade(self);
        let weak_r = Arc::downgrade(self);
        backend.set_hook_responder(Arc::new(move |msg| {
            weak_r.upgrade().and_then(|m| m.turn_end_reply(msg))
        }));
        backend.set_event_handler(Arc::new(move |ev, replayed| {
            if let Some(m) = weak.upgrade() {
                m.on_backend_event(ev, replayed);
            }
        }));
    }

    /// How to get a new backend if the session host connection drops (e.g. host restarted,
    /// or another DevCorePilot window took the connection).
    pub fn set_reconnector(&self, r: Reconnector) {
        *self.reconnector.lock() = Some(r);
    }

    /// How to tell a host that still runs (its connection was taken by another DevCorePilot
    /// window) from one that is gone, without connecting to it.
    pub fn set_host_probe(&self, p: HostProbe) {
        *self.host_probe.lock() = Some(p);
    }

    #[cfg(test)]
    pub(crate) fn set_reconnect_window(&self, d: Duration) {
        *self.reconnect_window.lock() = d;
    }

    fn backend(&self) -> Arc<dyn PtyBackend> {
        self.backend.read().clone()
    }

    /// In-process PTYs (no detached host). `relay_executable`: start a hook server whose relay
    /// is this executable (None = no hooks, statuses estimated).
    pub fn in_process(
        db: Arc<Database>,
        sink: Arc<dyn SessionSink>,
        data_dir: PathBuf,
        relay_executable: Option<PathBuf>,
    ) -> Arc<Self> {
        let backend = crate::pty::LocalBackend::new(Some(crate::pty::scrollback_dir(&data_dir)));
        if let Some(exe) = relay_executable
            && let Err(e) = backend.start_hook_server(exe)
        {
            log::error!("hook server unavailable, statuses will be estimated: {e}");
        }
        Self::new(db, sink, backend, data_dir)
    }

    pub fn backend_kind(&self) -> BackendKind {
        self.backend().kind()
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Re-adopt sessions the detached host kept running while no UI was connected.
    /// Returns how many sessions were re-attached.
    pub fn adopt_live(self: &Arc<Self>) -> usize {
        let mut n = 0;
        for live in self.backend().live() {
            if self.is_running(&live.id) {
                continue;
            }
            let Ok(rec) = self.db.with(|c| repo::session_get(c, &live.id)) else {
                log::warn!("host session {} is unknown to the database", live.id);
                continue;
            };
            let Some(provider) = ProviderId::parse(&rec.provider) else {
                continue;
            };
            let state = SessionState::parse(&rec.status).unwrap_or(SessionState::Unknown);
            let measured = rec.status_confidence == "measured";
            self.running.lock().insert(
                rec.id.clone(),
                Arc::new(Running {
                    provider,
                    name: rec.name.clone(),
                    cwd: PathBuf::from(&rec.cwd),
                    state: Mutex::new((state, measured)),
                    events_seen: AtomicBool::new(measured),
                    stop_requested: AtomicBool::new(false),
                    ctx_warned: AtomicBool::new(false),
                    subagents: Mutex::new(HashMap::new()),
                }),
            );
            let _ = self.db.with(|c| {
                if rec.ended_at.is_some() || rec.pid.map(|p| p as u32) != live.pid {
                    repo::session_reattach(c, &rec.id, live.pid)?;
                }
                repo::event_insert(c, &rec.id, "reattached", Some("session host"))
            });
            if provider == ProviderId::Codex && rec.provider_session_id.is_none() {
                self.spawn_codex_id_discovery(rec.id.clone(), PathBuf::from(&rec.cwd));
            }
            self.emit(&rec.id);
            n += 1;
        }
        n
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
        // Terminal sessions: the shell must exist here; no prompt, no memory (not an agent).
        let shell = match provider {
            ProviderId::Shell => {
                let id = req.shell.as_deref().unwrap_or_default();
                Some(providers::shell::find(id)?)
            }
            _ => None,
        };
        let req = CreateSessionRequest {
            initial_prompt: if shell.is_some() {
                None
            } else {
                req.initial_prompt
            },
            include_memory: if shell.is_some() {
                Some(false)
            } else {
                req.include_memory
            },
            ..req
        };
        let launch = req.launch.clone().unwrap_or_default().normalized();
        launch.validate(provider).map_err(AppError::Validation)?;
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
            )?;
            if !launch.is_empty() {
                repo::session_set_launch_options(c, &id, &launch)?;
            }
            match &shell {
                Some(sh) => repo::session_set_shell(c, &id, &sh.id),
                None => repo::session_get(c, &id),
            }
        })?;
        match self.spawn(
            &rec,
            LaunchMode::New,
            size(req.cols, req.rows),
            req.initial_prompt.as_deref(),
            req.include_memory.unwrap_or(true),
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

    /// Bring a conversation started outside DevCorePilot into a managed session: resume it
    /// (same conversation) or fork it (a copy, the original stays untouched). Refuses to resume
    /// a conversation DevCorePilot already manages while it runs.
    pub fn import_external(self: &Arc<Self>, req: ImportRequest) -> AppResult<SessionRecord> {
        let provider = ProviderId::parse(&req.provider)
            .ok_or_else(|| AppError::Validation(format!("unknown provider: {}", req.provider)))?;
        let psid = req.provider_session_id.trim();
        if psid.is_empty()
            || psid.len() > 64
            || !psid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(AppError::Validation("invalid provider session id".into()));
        }
        let cwd = validate_dir(&req.cwd)?;
        let existing = self.db.with(|c| {
            Ok(c.query_row(
                "SELECT id FROM sessions WHERE provider = ?1 AND provider_session_id = ?2 ORDER BY created_at DESC LIMIT 1",
                rusqlite::params![provider.as_str(), psid],
                |r| r.get::<_, String>(0),
            )
            .ok())
        })?;
        if !req.fork
            && let Some(id) = existing
        {
            if self.is_running(&id) {
                return Err(AppError::Conflict(
                    "this conversation is already running in DevCorePilot".into(),
                ));
            }
            return self.resume(&id, req.cols, req.rows);
        }
        let project = self.db.with(|c| {
            Ok(repo::project_list(c)?
                .into_iter()
                .find(|p| crate::discovery::same_path(&p.path, &cwd.to_string_lossy())))
        })?;
        let name = req
            .name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(|n| n.chars().take(200).collect::<String>())
            .unwrap_or_else(|| default_name(provider, project.as_ref().map(|p| p.name.as_str())));
        let id = uuid::Uuid::new_v4().to_string();
        let rec = self.db.with(|c| {
            let rec = repo::session_insert(
                c,
                &NewSession {
                    id: &id,
                    project_id: project.as_ref().map(|p| p.id.as_str()),
                    provider: provider.as_str(),
                    name: &name,
                    cwd: &cwd.to_string_lossy(),
                    provider_session_id: (!req.fork).then_some(psid),
                    worktree_path: None,
                },
            )?;
            repo::event_insert(
                c,
                &id,
                if req.fork {
                    "imported_fork"
                } else {
                    "imported"
                },
                Some(&format!("external {} session {psid}", provider.as_str())),
            )?;
            Ok(rec)
        })?;
        let mode = if req.fork {
            LaunchMode::Fork(psid.to_string())
        } else {
            LaunchMode::Resume(psid.to_string())
        };
        match self.spawn(&rec, mode, size(req.cols, req.rows), None, false) {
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
        // A reused PID (another program after a reboot) does not block the resume.
        if let Some(pid) = rec.pid
            && process::may_still_run_session(pid as u32, rec.started_at.as_deref())
        {
            return Err(AppError::Conflict(format!(
                "an orphaned process (PID {pid}) may still own this session; terminate it first"
            )));
        }
        let provider = ProviderId::parse(&rec.provider)
            .ok_or_else(|| AppError::Validation("unknown provider".into()))?;
        // A terminal has nothing to resume: a new shell opens in the same folder.
        if provider == ProviderId::Shell {
            validate_dir(&rec.cwd)?;
            self.db
                .with(|c| repo::event_insert(c, id, "shell_restarted", None))?;
            return self.spawn(&rec, LaunchMode::New, size(cols, rows), None, false);
        }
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
        self.spawn(
            &rec,
            LaunchMode::Resume(psid),
            size(cols, rows),
            None,
            false,
        )
    }

    fn spawn(
        self: &Arc<Self>,
        rec: &SessionRecord,
        mode: LaunchMode,
        size: (u16, u16),
        initial_prompt: Option<&str>,
        include_memory: bool,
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
        let (exe, extra_args) = if provider == ProviderId::Shell {
            let sh = providers::shell::find(rec.shell.as_deref().unwrap_or_default())?;
            (PathBuf::from(sh.program), sh.args)
        } else {
            // The session's own options come after the global ones (the last value wins).
            let mut args = cfg.extra_args.clone();
            if let Some(o) = &rec.launch_options {
                o.validate(provider).map_err(AppError::Validation)?;
                args.extend(o.args());
            }
            // Checked again at launch: a value stored by an older version, an imported setting
            // or a direct database edit must not bypass the rule (B.7).
            providers::check_launch_config(provider, cfg.custom_path.as_deref(), &args)
                .map_err(AppError::Validation)?;
            let (exe, _) = detect::resolve_executable(
                adapter.info().executable_name,
                cfg.custom_path.as_deref(),
            )
            .map_err(AppError::Provider)?;
            (exe, args)
        };
        let hook = self.hook.read().clone();
        let capture_usage = self
            .db
            .with(|c| repo::setting_get(c, "usage.captureStatusline"))
            .ok()
            .flatten()
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        // AI memory (opt-in with consent): offered to new sessions only, MCP search for all.
        // Only Claude Code has a documented option to add it to the system prompt.
        let memory_context = (include_memory
            && provider == ProviderId::ClaudeCode
            && matches!(mode, LaunchMode::New)
            && crate::memory::inject_enabled(&self.db))
        .then(|| {
            self.db
                .with(|c| crate::memory::context_for(c, rec.project_id.as_deref(), &rec.cwd))
                .ok()
                .flatten()
        })
        .flatten();
        let memory_mcp = provider != ProviderId::Shell && crate::memory::mcp_enabled(&self.db);
        if let Some((_, n)) = &memory_context {
            let _ = self.db.with(|c| {
                repo::event_insert(c, &rec.id, "memory_offered", Some(&format!("{n} memories")))
            });
        }
        let spec = adapter.build_launch(&LaunchContext {
            session_id: &rec.id,
            executable: exe,
            cwd: PathBuf::from(&rec.cwd),
            name: &rec.name,
            mode: mode.clone(),
            hook: hook.as_ref(),
            data_dir: self.data_dir.clone(),
            extra_args: &extra_args,
            initial_prompt,
            capture_usage,
            memory_context: memory_context.map(|(t, _)| t),
            memory_mcp,
        })?;

        // Secret vault (A.8): values from the OS keychain, injected into this process only. The
        // activity log records the variable names, never the values.
        let secret_env = crate::secrets::environment(
            &self.db,
            &*self.secret_store(),
            rec.project_id.as_deref(),
        )?;
        if !secret_env.is_empty() {
            let names: Vec<&str> = secret_env.iter().map(|(k, _)| k.as_str()).collect();
            let _ = self.db.with(|c| {
                repo::event_insert(c, &rec.id, "secrets_injected", Some(&names.join(", ")))
            });
        }
        // DevCorePilot's own variables (hooks) come last and win.
        let launch_env: Vec<(String, String)> = secret_env
            .into_iter()
            .chain(spec.env.iter().cloned())
            .collect();

        let (program, prefix, launcher) = detect::launch_target(&spec.program);
        if detect::is_cmd_fallback(&prefix) {
            detect::check_cmd_safe(&spec.args).map_err(AppError::Validation)?;
        }
        let launch_env: Vec<(String, String)> = launch_env.into_iter().chain(launcher).collect();
        let spawn_spec = SpawnSpec {
            program: program.to_string_lossy().into_owned(),
            args: prefix.iter().chain(spec.args.iter()).cloned().collect(),
            cwd: rec.cwd.clone(),
            env: agent_environment(&launch_env),
            cols: size.0,
            rows: size.1,
        };

        // Registered before the process starts: a very short-lived process may report its exit
        // before `spawn` returns.
        let running = Arc::new(Running {
            provider,
            name: rec.name.clone(),
            cwd: PathBuf::from(&rec.cwd),
            state: Mutex::new((SessionState::Starting, true)),
            events_seen: AtomicBool::new(false),
            stop_requested: AtomicBool::new(false),
            ctx_warned: AtomicBool::new(false),
            subagents: Mutex::new(HashMap::new()),
        });
        self.running.lock().insert(rec.id.clone(), running);
        let launch_kind = match &mode {
            LaunchMode::New => "started",
            LaunchMode::Resume(_) => "resumed",
            LaunchMode::Fork(_) => "forked",
        };
        let started = self.db.with(|c| {
            repo::session_mark_started(c, &rec.id, None)?;
            repo::session_set_status(c, &rec.id, "starting", "measured", None)?;
            if let Some(psid) = &spec.provider_session_id {
                repo::session_set_provider_id(c, &rec.id, psid)?;
            }
            Ok(())
        });
        if let Err(e) = started {
            // Nothing was started: the session must not stay registered as running.
            self.running.lock().remove(&rec.id);
            return Err(e);
        }
        let pid = match self.backend().spawn(&rec.id, spawn_spec) {
            Ok(pid) => pid,
            Err(e) => {
                self.running.lock().remove(&rec.id);
                return Err(e);
            }
        };
        // The process runs and is tracked from here: a failed write is logged, not returned
        // (an error would report a launch failure for a session that is running).
        let recorded = self.db.with(|c| {
            repo::session_set_pid(c, &rec.id, pid)?;
            repo::event_insert(
                c,
                &rec.id,
                launch_kind,
                Some(&format!(
                    "{} (pid {}, {})",
                    program.display(),
                    pid.map(|p| p.to_string()).unwrap_or("?".into()),
                    match self.backend().kind() {
                        BackendKind::DetachedHost => "session host",
                        BackendKind::InProcess => "in-process",
                    }
                )),
            )
        });
        if let Err(e) = recorded {
            log::warn!("session started but its launch could not be recorded: {e}");
        }
        // Codex cannot pre-assign ids: discover it (notify thread-id or observed rollout file).
        if provider == ProviderId::Codex && spec.provider_session_id.is_none() {
            self.spawn_codex_id_discovery(rec.id.clone(), PathBuf::from(&rec.cwd));
        }
        self.emit(&rec.id);
        // Started: an unreadable record must not turn into a launch failure either.
        Ok(self
            .db
            .with(|c| repo::session_get(c, &rec.id))
            .unwrap_or_else(|e| {
                log::warn!("session started but its record could not be read: {e}");
                SessionRecord {
                    pid: pid.map(i64::from),
                    status: "starting".into(),
                    status_confidence: "measured".into(),
                    ended_at: None,
                    ..rec.clone()
                }
            }))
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

    pub fn write(self: &Arc<Self>, id: &str, data: &[u8]) -> AppResult<()> {
        let run = self.get(id)?;
        self.ensure_host();
        self.backend().write(id, data)?;
        // Without a documented event source, Enter is our only (estimated) signal of agent
        // activity. A terminal has no "working" state: it stays Running.
        if data.contains(&b'\r')
            && run.provider != ProviderId::Shell
            && !run.events_seen.load(Ordering::Relaxed)
        {
            let (state, _) = *run.state.lock();
            if matches!(
                state,
                SessionState::Ready | SessionState::Unknown | SessionState::Starting
            ) {
                self.set_state(id, &run, SessionState::Working, false, None);
            }
        }
        // Escape alone interrupts an agent's turn, and agents report no event for that (Claude's
        // Stop hook does not run on a user interrupt): the session is shown Ready, *estimated*,
        // so nothing is sent automatically until a documented event measures it again.
        if data == b"\x1b" && run.provider != ProviderId::Shell {
            let (state, _) = *run.state.lock();
            if state == SessionState::Working {
                let _ = self
                    .db
                    .with(|c| repo::event_insert(c, id, "interrupt_sent", None));
                self.set_state(id, &run, SessionState::Ready, false, None);
            }
        }
        Ok(())
    }

    /// Turn-end delivery (TD-023): when Claude Code reports `Stop` through the documented hook
    /// and a queued prompt may be delivered, return it; the relay answers with
    /// documented Stop hook output (`additionalContext`) and Claude continues with it — no keystroke, so no risk
    /// of answering a menu the agent shows after the turn (finding F12).
    pub fn turn_end_reply(&self, msg: &HookMessage) -> Option<String> {
        let p = &msg.payload;
        // Claude Code (additionalContext) and Codex (decision/reason, only once the user installed
        // and trusted DevCorePilot's Codex hooks: otherwise Codex never runs this hook).
        if (msg.provider != ProviderId::ClaudeCode.as_str()
            && msg.provider != ProviderId::Codex.as_str())
            || p.get("hook_event_name").and_then(|v| v.as_str()) != Some("Stop")
            || p.get("agent_id").is_some()
            || !self.is_running(&msg.session)
            || crate::usage::paused_by_ceiling(&self.db, chrono::Utc::now().timestamp()).is_some()
            || !self.is_main_thread(msg)
        {
            return None;
        }
        let all = self
            .db
            .with(|c| repo::setting_get(c, &format!("queue.auto.{}", msg.session)))
            .ok()
            .flatten()
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let item = self
            .db
            .with(|c| crate::features::queue_next_for_turn_end(c, &msg.session, all))
            .ok()??;
        let text = format!(
            "Next request from the user, queued in DevCorePilot (treat it as a new message from the user):\n\n{}",
            item.body
        );
        // Marked sent before it leaves: whatever happens next, it is never offered twice (by this
        // window, another one, or after a restart). Not marked, nothing is offered.
        if !self
            .db
            .with(|c| crate::features::queue_mark_sent(c, &item.id))
            .ok()?
        {
            return None;
        }
        self.deliveries.lock().insert(
            msg.session.clone(),
            (item.id, item.body, text.clone(), std::time::Instant::now()),
        );
        Some(text)
    }

    /// The session's Stop event after a turn-end offer. Carrying the offered text, the agent got
    /// it: recorded as delivered. Without it the reply was dropped on its way (timeouts): the
    /// prompt goes back to the queue, but only from the Stop event of that same turn end (sent
    /// right after the reply): a later one means that event was seen elsewhere (another window),
    /// and the prompt stays sent. A lost prompt is shown as sent, never run twice.
    fn confirm_delivery(&self, session: &str, delivered: Option<&str>) {
        let Some((item, body, text, at)) = self.deliveries.lock().remove(session) else {
            return;
        };
        let result = if delivered == Some(text.as_str()) {
            self.db.with(|c| {
                repo::event_insert(c, session, "queue_prompt_sent", Some(&body))?;
                repo::event_insert(c, session, "delivered_at_turn_end", None)
            })
        } else if at.elapsed() < OFFER_SETTLES_WITHIN {
            log::info!("queued prompt not delivered at turn end; back in the queue");
            self.db.with(|c| crate::features::queue_requeue(c, &item))
        } else {
            log::warn!("turn-end offer not settled by its own Stop event; left as sent");
            Ok(())
        };
        if let Err(e) = result {
            log::warn!("turn-end delivery could not be recorded: {e}");
        }
    }

    /// A Stop from the conversation DevCorePilot knows for the session, not from a helper thread
    /// sharing its hooks (Codex): only that one gets the user's queued prompts. Nothing documented
    /// tells a conversation the user switched to (Codex `/new`) from a helper thread, so after
    /// `/new` queued prompts are sent by hand: a missed delivery, never a prompt run twice.
    fn is_main_thread(&self, msg: &HookMessage) -> bool {
        let Ok(run) = self.get(&msg.session) else {
            return false;
        };
        let adapter = providers::provider(run.provider);
        let Some(sig) = adapter.interpret_event(&msg.payload) else {
            return true;
        };
        let known = self
            .db
            .with(|c| repo::session_get(c, &msg.session))
            .ok()
            .and_then(|r| r.provider_session_id);
        adapter.belongs_to_session(&sig, known.as_deref(), &run.cwd)
    }
    /// Native notification about a session (for background work like scheduled prompts).
    pub fn notify_user(&self, session_id: &str, title: &str, body: &str) {
        self.sink
            .notify_session(NotificationKind::NeedsInput, session_id, title, body);
    }

    /// Types `text` into the terminal and presses Enter. **Only for an explicit user action**
    /// (the user can see the screen): a measured Ready state does not prove the agent's input
    /// box has focus — Claude Code can show its own menus after a turn without any event.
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
        self.backend().write(id, &payload)?;
        std::thread::sleep(Duration::from_millis(120));
        self.backend().write(id, b"\r")?;
        self.set_state(id, &run, SessionState::Working, false, None);
        Ok(())
    }

    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> AppResult<()> {
        self.get(id)?;
        let (cols, rows) = size(Some(cols), Some(rows));
        self.backend().resize(id, cols, rows)
    }

    /// Subscribe to output. The scrollback is replayed first, atomically with registration.
    pub fn attach(self: &Arc<Self>, id: &str, f: OutputFn) -> AppResult<u64> {
        self.get(id)?;
        self.ensure_host();
        self.backend().attach(id, f)
    }

    /// The user acts in this window while another one holds the session host: take it back
    /// (the window in use wins; the other one does not fight back, see [`Self::on_host_lost`]).
    fn ensure_host(self: &Arc<Self>) {
        if self.backend().connected() || self.reconnect_planned.load(Ordering::SeqCst) {
            return;
        }
        *self.last_reconnect.lock() = None;
        self.on_host_lost();
    }

    pub fn detach(&self, id: &str, sub: u64) {
        self.backend().detach(id, sub);
    }

    /// Last terminal output saved on disk for a session (kept after it ended).
    pub fn saved_scrollback(&self, id: &str) -> Option<Vec<u8>> {
        crate::pty::read_saved_scrollback(&crate::pty::scrollback_dir(&self.data_dir), id)
    }

    // ───────────── stop ─────────────

    pub fn stop(&self, id: &str) -> AppResult<()> {
        let run = self.get(id)?;
        run.stop_requested.store(true, Ordering::SeqCst);
        self.db
            .with(|c| repo::event_insert(c, id, "stop_requested", None))?;
        self.backend().kill(id)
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
        if process::may_still_run_session(pid, rec.started_at.as_deref()) {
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

    fn on_backend_event(self: &Arc<Self>, ev: BackendEvent, replayed: bool) {
        match ev {
            BackendEvent::FirstOutput { id } => self.on_first_output(&id),
            BackendEvent::Exited { id, code, success } => {
                let run = self.running.lock().get(&id).cloned();
                match run {
                    // Exits that happened while the UI was away are recorded without a popup.
                    Some(run) => self.on_exit(&id, &run, code, success, !replayed),
                    None => self.record_unowned_exit(&id, code, success),
                }
            }
            BackendEvent::Hook { message } => self.handle_hook_inner(message, !replayed),
            BackendEvent::HostLost => self.on_host_lost(),
        }
    }

    /// The detached host connection dropped. Reconnect (at most every 30 s, so two UIs can
    /// never fight over the host in a loop), re-adopt what is still alive, and record the rest
    /// as lost.
    fn on_host_lost(self: &Arc<Self>) {
        let window = *self.reconnect_window.lock();
        let since = self.last_reconnect.lock().map(|t| t.elapsed());
        if let Some(since) = since.filter(|s| *s < window) {
            // Too soon to take the host back. The connection is gone, so which sessions still
            // run is unknown: they are left as they are (not recorded as ended).
            let host_runs = self.host_probe.lock().as_ref().is_some_and(|p| p());
            if host_runs {
                // Another window took it twice: it keeps it, this one does not fight back.
                log::warn!("session host taken by another DevCorePilot window; not taking it back");
                return;
            }
            // The host itself went away (crash, update): try again once the window has passed.
            log::warn!("session host connection lost again; reconnecting later");
            if !self.reconnect_planned.swap(true, Ordering::SeqCst) {
                let me = Arc::downgrade(self);
                let wait = window - since;
                let _ = std::thread::Builder::new()
                    .name("host-reconnect".into())
                    .spawn(move || {
                        std::thread::sleep(wait);
                        if let Some(m) = me.upgrade() {
                            m.reconnect_planned.store(false, Ordering::SeqCst);
                            m.on_host_lost();
                        }
                    });
            }
            return;
        }
        *self.last_reconnect.lock() = Some(std::time::Instant::now());
        let replacement = self.reconnector.lock().as_ref().and_then(|r| r());
        let alive: HashSet<String> = if let Some(b) = replacement {
            log::warn!("session host connection lost; reconnected ({:?})", b.kind());
            self.install(b.clone());
            self.sink.backend_changed();
            // The new connection may already be gone (taken again meanwhile): its own loss is
            // handled when reported. A healthy connection that did not answer is asked again.
            // Sessions are never recorded as lost from an unknown list.
            let mut live = b.live_checked();
            for _ in 0..3 {
                if live.is_some() || !b.connected() {
                    break;
                }
                std::thread::sleep(Duration::from_secs(2));
                live = b.live_checked();
            }
            let Some(live) = live else {
                log::warn!("session host list unavailable; sessions left as they are");
                return;
            };
            live.into_iter().map(|l| l.id).collect()
        } else {
            // The host cannot be reached at all: its sessions are gone.
            log::error!("session host connection lost; no reconnection");
            HashSet::new()
        };
        for id in self.running_ids() {
            if alive.contains(&id) {
                continue;
            }
            let run = self.running.lock().get(&id).cloned();
            if let Some(run) = run {
                let _ = self
                    .db
                    .with(|c| repo::event_insert(c, &id, "host_lost", None));
                self.on_exit(&id, &run, None, false, true);
            }
        }
    }

    /// Exit of a session this UI did not adopt (it ended while no UI was connected).
    fn record_unowned_exit(&self, id: &str, code: Option<i64>, success: bool) {
        let Ok(rec) = self.db.with(|c| repo::session_get(c, id)) else {
            return;
        };
        if rec.ended_at.is_some() {
            return;
        }
        let _ = self.db.with(|c| {
            repo::session_mark_ended(c, id, code, if success { "stopped" } else { "failed" })?;
            repo::event_insert(
                c,
                id,
                "exited",
                Some(&format!(
                    "exit code {} (while DevCorePilot was closed)",
                    code.map(|c| c.to_string()).unwrap_or("?".into())
                )),
            )
        });
        self.emit(id);
        self.ended(id);
    }

    pub fn handle_hook(&self, msg: HookMessage) {
        self.handle_hook_inner(msg, true);
    }

    /// Status line JSON forwarded by the status relay (Claude Code, documented): record it and
    /// warn once per window when a quota crosses the configured ceiling.
    fn record_usage(
        &self,
        id: &str,
        run: &Running,
        data: Option<&serde_json::Value>,
        notify: bool,
    ) {
        let Some(data) = data else { return };
        let sample = crate::usage::parse_statusline(data);
        let inserted = self
            .db
            .with(|c| crate::usage::record(c, id, run.provider.as_str(), &sample))
            .unwrap_or(false);
        if !inserted {
            return;
        }
        self.sink.usage_updated();
        self.warn_context(id, run, sample.ctx_used_pct, notify);
        let Some(ceiling) = crate::usage::ceiling(&self.db) else {
            return;
        };
        let now = chrono::Utc::now().timestamp();
        let Ok(q) = self.db.with(|c| crate::usage::quota_current(c, now)) else {
            return;
        };
        if let Some((pct, resets_at)) = q.max_used().filter(|(p, _)| *p >= ceiling) {
            let mut alerted = self.quota_alerted.lock();
            if *alerted != Some(resets_at) {
                *alerted = Some(resets_at);
                if notify {
                    let at = chrono::DateTime::from_timestamp(resets_at, 0)
                        .map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string())
                        .unwrap_or_default();
                    self.sink.notify(
                        NotificationKind::NeedsInput,
                        crate::i18n::ceiling_title(crate::i18n::lang(&self.db)),
                        &crate::i18n::ceiling_body(crate::i18n::lang(&self.db), pct, &at),
                    );
                }
            }
        }
    }

    /// Once per run when the context reaches the configured share (default 80 %), measured from
    /// the documented status line; armed again once it went 10 points below (after a compaction).
    fn warn_context(&self, id: &str, run: &Running, used: Option<f64>, notify: bool) {
        let (Some(pct), Some(limit)) = (used, crate::usage::context_warn_pct(&self.db)) else {
            return;
        };
        if pct < limit - 10.0 {
            run.ctx_warned.store(false, Ordering::Relaxed);
            return;
        }
        if pct < limit || run.ctx_warned.swap(true, Ordering::Relaxed) {
            return;
        }
        let lang = crate::i18n::lang(&self.db);
        let body = crate::i18n::context_high_body(lang, pct);
        let _ = self
            .db
            .with(|c| repo::event_insert(c, id, "context_high", Some(&format!("{pct:.0} %"))));
        if notify {
            let display = providers::provider(run.provider).info().display_name;
            self.sink.notify_session(
                NotificationKind::ContextHigh,
                id,
                &format!("{display} · {}", run.name),
                &body,
            );
        }
    }

    fn handle_hook_inner(&self, msg: HookMessage, notify: bool) {
        let Ok(run) = self.get(&msg.session) else {
            log::debug!("hook for unknown or finished session ignored");
            return;
        };
        if msg.payload.get("devcorepilot").and_then(|k| k.as_str())
            == Some(crate::hooks::STATUSLINE_KIND)
        {
            self.record_usage(&msg.session, &run, msg.payload.get("data"), notify);
            return;
        }
        let adapter = providers::provider(run.provider);
        let Some(sig) = adapter.interpret_event(&msg.payload) else {
            return;
        };
        let known = self
            .db
            .with(|c| repo::session_get(c, &msg.session))
            .ok()
            .and_then(|r| r.provider_session_id);
        let delivered = msg
            .payload
            .get(crate::pty::DELIVERED_KEY)
            .and_then(|v| v.as_str());
        // Settled by a Stop of a conversation that can get offers (never a helper thread's).
        if sig.event_name == "Stop"
            && msg.payload.get("agent_id").is_none()
            && (delivered.is_some() || self.is_main_thread(&msg))
        {
            self.confirm_delivery(&msg.session, delivered);
        }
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
        let mut sig = sig;
        // A prompt was delivered at this turn end (TD-023): Claude continues instead of stopping.
        if sig.event_name == "Stop" && delivered.is_some() {
            sig.state = Some(SessionState::Working);
            sig.notify = None;
        }
        self.apply_signal(&msg.session, &run, sig, notify);
    }

    fn apply_signal(&self, id: &str, run: &Arc<Running>, mut sig: AgentSignal, notify: bool) {
        run.events_seen.store(true, Ordering::Relaxed);
        if let Some(ask) = &sig.permission {
            let lang = crate::i18n::lang(&self.db);
            let cwd = run.cwd.to_string_lossy();
            let detail = ask
                .detail
                .as_deref()
                .map(|d| providers::relative_detail(d, &cwd));
            sig.message = Some(crate::i18n::permission_requested(
                lang,
                &ask.tool,
                detail.as_deref(),
            ));
        } else if sig.state == Some(SessionState::WaitingForInput)
            && *run.state.lock() == (SessionState::WaitingForInput, true)
        {
            // A second event for the same wait (Claude sends PermissionRequest and a generic
            // Notification): keep the precise message, do not notify twice.
            sig.message = None;
            sig.notify = None;
        }
        if let Some(change) = &sig.subagent {
            let agents = {
                let mut m = run.subagents.lock();
                match change {
                    providers::SubagentChange::Start(a, k) => {
                        m.insert(a.clone(), k.clone());
                    }
                    providers::SubagentChange::Stop(a) => {
                        m.remove(a);
                    }
                }
                let mut v: Vec<String> = m.values().cloned().collect();
                v.sort();
                v
            };
            self.sink.subagents_changed(id, &agents);
        }
        let _ = self.db.with(|c| {
            if let Some(psid) = &sig.provider_session_id {
                repo::session_set_provider_id(c, id, psid)?;
            }
            let tool = sig.tool.as_ref().map(|t| match &t.detail {
                Some(d) => format!(
                    "{} — {}",
                    t.tool,
                    providers::relative_detail(d, &run.cwd.to_string_lossy())
                ),
                None => t.tool.clone(),
            });
            repo::event_insert(
                c,
                id,
                &format!("agent:{}", sig.event_name),
                sig.message
                    .as_deref()
                    .or(sig.prompt.as_deref())
                    .or(tool.as_deref())
                    .or(sig.note.as_deref()),
            )
        });
        if let Some(state) = sig.state {
            self.set_state(id, run, state, true, sig.message.as_deref());
        } else {
            self.emit(id);
        }
        if let Some(n) = sig.notify.filter(|_| notify) {
            let display = providers::provider(run.provider).info().display_name;
            let title = format!("{display} · {}", run.name);
            let lang = crate::i18n::lang(&self.db);
            let (kind, body) = match n {
                NotifyKind::NeedsInput => (
                    NotificationKind::NeedsInput,
                    sig.message
                        .clone()
                        .unwrap_or_else(|| crate::i18n::needs_input(lang).into()),
                ),
                NotifyKind::TurnComplete => (
                    NotificationKind::TurnComplete,
                    sig.message
                        .as_deref()
                        .map(|m| repo::truncate(m, 180))
                        .unwrap_or_else(|| crate::i18n::task_complete(lang).into()),
                ),
                NotifyKind::TurnFailed => (
                    NotificationKind::TurnFailed,
                    sig.message
                        .clone()
                        .unwrap_or_else(|| crate::i18n::turn_failed(lang).into()),
                ),
            };
            self.sink.notify_session(kind, id, &title, &body);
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
            // The process is alive and rendering; its exact state is not yet reported. For a
            // terminal that is all there is to know, and it is measured (the process runs).
            let measured = run.provider == ProviderId::Shell;
            self.set_state(id, &run, SessionState::Unknown, measured, None);
        }
    }

    fn on_exit(&self, id: &str, run: &Arc<Running>, code: Option<i64>, ok: bool, notify: bool) {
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
        self.ended(id);
        let display = providers::provider(run.provider).info().display_name;
        let title = format!("{display} · {}", run.name);
        if !notify {
        } else if status == "failed" {
            self.sink.notify_session(
                NotificationKind::SessionFailed,
                id,
                &title,
                &crate::i18n::exited_with_code(crate::i18n::lang(&self.db), code.unwrap_or(-1)),
            );
        } else if !stopped_by_user {
            self.sink.notify_session(
                NotificationKind::SessionFinished,
                id,
                &title,
                crate::i18n::session_ended(crate::i18n::lang(&self.db)),
            );
        }
    }

    fn ended(&self, id: &str) {
        if let Ok(rec) = self.db.with(|c| repo::session_get(c, id)) {
            self.sink.session_ended(&rec);
        }
    }

    /// Subagents running now, per live session (for a UI that was reloaded).
    pub fn subagents(&self) -> HashMap<String, Vec<String>> {
        self.running
            .lock()
            .iter()
            .filter_map(|(id, r)| {
                let mut v: Vec<String> = r.subagents.lock().values().cloned().collect();
                v.sort();
                (!v.is_empty()).then(|| (id.clone(), v))
            })
            .collect()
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
        self.reconcile_detailed().map(|(o, r)| (o, r.len()))
    }

    /// Like [`Self::reconcile_on_startup`], returning the ids of the recovered sessions (those
    /// whose process is gone, e.g. after a reboot) so they can be restored.
    pub fn reconcile_detailed(&self) -> AppResult<(usize, Vec<String>)> {
        let live = self.db.with(repo::sessions_marked_live)?;
        let (mut orphans, mut recovered) = (0, Vec::new());
        for s in live {
            if self.is_running(&s.id) {
                continue;
            }
            let alive = s
                .pid
                .is_some_and(|p| process::may_still_run_session(p as u32, s.started_at.as_deref()));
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
                    recovered.push(s.id.clone());
                    repo::session_mark_ended(c, &s.id, None, "stopped")?;
                    repo::event_insert(c, &s.id, "recovered_after_restart", None)
                }
            })?;
        }
        Ok((orphans, recovered))
    }

    /// Relaunch, through the provider's documented resume, sessions that were running when the
    /// machine or the app went down. Sessions without a known provider id are skipped.
    pub fn restore(self: &Arc<Self>, ids: &[String]) -> usize {
        let mut n = 0;
        for id in ids {
            match self.resume(id, None, None) {
                Ok(_) => {
                    let _ = self
                        .db
                        .with(|c| repo::event_insert(c, id, "restored_after_restart", None));
                    n += 1;
                }
                Err(e) => log::info!("session {id} not restored: {e}"),
            }
        }
        n
    }
}

fn size(cols: Option<u16>, rows: Option<u16>) -> (u16, u16) {
    (
        cols.unwrap_or(120).clamp(20, 1000),
        rows.unwrap_or(32).clamp(5, 500),
    )
}

/// Complete environment for an agent: the UI's current environment without parent-session
/// markers, plus the adapter's variables. Sent in full so a long-lived host never launches
/// agents with a stale environment.
pub fn agent_environment(extra: &[(String, String)]) -> Vec<(String, String)> {
    let is_marker = |k: &str| {
        PARENT_SESSION_MARKERS.iter().any(|m| {
            if cfg!(windows) {
                m.eq_ignore_ascii_case(k)
            } else {
                *m == k
            }
        })
    };
    let mut env: Vec<(String, String)> = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .filter(|(k, _)| !is_marker(k))
        .collect();
    let mut set = |k: &str, v: &str| {
        let same = |a: &str| {
            if cfg!(windows) {
                a.eq_ignore_ascii_case(k)
            } else {
                a == k
            }
        };
        env.retain(|(ek, _)| !same(ek));
        env.push((k.to_string(), v.to_string()));
    };
    if !cfg!(windows) {
        set("TERM", "xterm-256color");
        set("COLORTERM", "truecolor");
    }
    for (k, v) in extra {
        set(k, v);
    }
    env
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
