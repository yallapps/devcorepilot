//! Tauri commands: thin, validated wrappers over the domain modules.
//! Blocking work runs on the blocking thread pool, never on the main/UI thread.

use crate::db::repo::{self, Project, ProviderConfig, SessionFilter, SessionRecord};
use crate::error::{AppError, AppResult};
use crate::git;
use crate::providers::{self, ProviderDetection, ProviderId, ProviderInfo, detect};
use crate::session::CreateSessionRequest;
use crate::state::AppState;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager, State};

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Process(e.to_string()))?
}

pub(crate) fn check_id(id: &str) -> AppResult<()> {
    if id.len() != 36 || uuid::Uuid::parse_str(id).is_err() {
        return Err(AppError::Validation("invalid id".into()));
    }
    Ok(())
}

// ───────────── App ─────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: String,
    platform: &'static str,
    arch: &'static str,
    data_dir: String,
    db_path: Option<String>,
    schema_version: i64,
    git_version: Option<String>,
    running_sessions: usize,
    /// "detached-host" (sessions survive Quit) or "in-process".
    session_backend: crate::pty::BackendKind,
    backend_note: Option<String>,
}

#[tauri::command]
pub async fn app_info(app: AppHandle, state: State<'_, Arc<AppState>>) -> AppResult<AppInfo> {
    let st = state.inner().clone();
    let version = app.package_info().version.to_string();
    blocking(move || {
        Ok(AppInfo {
            version,
            platform: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            data_dir: st.data_dir.to_string_lossy().into_owned(),
            db_path: st.db.path().map(|p| p.to_string_lossy().into_owned()),
            schema_version: st.db.schema_version()?,
            git_version: git::version(),
            running_sessions: st.sessions.running_ids().len(),
            session_backend: st.sessions.backend_kind(),
            backend_note: st.backend_note.clone(),
        })
    })
    .await
}

/// Quit the application. In-process sessions are always stopped (they stay resumable through
/// their provider). Sessions owned by the detached host keep running unless `stop_sessions`.
#[tauri::command]
pub async fn app_quit(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    stop_sessions: Option<bool>,
) -> AppResult<()> {
    state
        .quitting
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let st = state.inner().clone();
    let stop = stop_sessions.unwrap_or(true)
        || st.sessions.backend_kind() == crate::pty::BackendKind::InProcess;
    blocking(move || {
        if stop {
            st.sessions.stop_all();
            let end = std::time::Instant::now() + std::time::Duration::from_secs(4);
            while !st.sessions.running_ids().is_empty() && std::time::Instant::now() < end {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        Ok(())
    })
    .await?;
    app.exit(0);
    Ok(())
}

/// Launch DevCorePilot (in the tray) when the user logs in.
#[tauri::command]
pub fn autostart_get(app: AppHandle) -> AppResult<bool> {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch()
        .is_enabled()
        .map_err(|e| AppError::Process(e.to_string()))
}

#[tauri::command]
pub fn autostart_set(app: AppHandle, enabled: bool) -> AppResult<bool> {
    use tauri_plugin_autostart::ManagerExt;
    let al = app.autolaunch();
    if enabled { al.enable() } else { al.disable() }
        .map_err(|e| AppError::Process(e.to_string()))?;
    al.is_enabled()
        .map_err(|e| AppError::Process(e.to_string()))
}

/// Last terminal output of a session saved on disk (read-only replay once it has ended).
#[tauri::command]
pub async fn session_saved_scrollback(
    state: State<'_, Arc<AppState>>,
    id: String,
) -> AppResult<tauri::ipc::Response> {
    check_id(&id)?;
    let st = state.inner().clone();
    let bytes = blocking(move || Ok(st.sessions.saved_scrollback(&id).unwrap_or_default())).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub fn app_hide(app: AppHandle) -> AppResult<()> {
    if let Some(w) = app.get_webview_window("main") {
        w.hide().map_err(|e| AppError::Process(e.to_string()))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn db_backup(state: State<'_, Arc<AppState>>, target_dir: String) -> AppResult<String> {
    let st = state.inner().clone();
    blocking(move || {
        let dir = PathBuf::from(&target_dir);
        if !dir.is_absolute() || !dir.is_dir() {
            return Err(AppError::Validation("choose an existing folder".into()));
        }
        let name = format!(
            "devcorepilot-backup-{}.db",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        );
        let target = dir.join(name);
        st.db.backup_to(&target)?;
        Ok(target.to_string_lossy().into_owned())
    })
    .await
}

// ───────────── Settings ─────────────

#[tauri::command]
pub async fn settings_get(
    state: State<'_, Arc<AppState>>,
) -> AppResult<serde_json::Map<String, serde_json::Value>> {
    state.db.with(repo::settings_all)
}

#[tauri::command]
pub async fn setting_set(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    key: String,
    value: serde_json::Value,
) -> AppResult<()> {
    if key.is_empty()
        || key.len() > 64
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
    {
        return Err(AppError::Validation("invalid setting key".into()));
    }
    if serde_json::to_string(&value)?.len() > 64 * 1024 {
        return Err(AppError::Validation("setting value too large".into()));
    }
    state.db.with(|c| repo::setting_set(c, &key, &value))?;
    if key == crate::i18n::RESOLVED_SETTING {
        crate::retitle_tray(
            &app,
            crate::i18n::Lang::parse(value.as_str().unwrap_or("en")),
        );
    }
    Ok(())
}

// ───────────── Providers ─────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderEntry {
    info: ProviderInfo,
    config: ProviderConfig,
}

#[tauri::command]
pub async fn providers_list(state: State<'_, Arc<AppState>>) -> AppResult<Vec<ProviderEntry>> {
    ProviderId::ALL
        .iter()
        .map(|id| {
            Ok(ProviderEntry {
                info: providers::provider(*id).info(),
                config: state
                    .db
                    .with(|c| repo::provider_config_get(c, id.as_str()))?,
            })
        })
        .collect()
}

#[tauri::command]
pub async fn providers_detect(
    state: State<'_, Arc<AppState>>,
) -> AppResult<Vec<ProviderDetection>> {
    let st = state.inner().clone();
    let mut handles = Vec::new();
    for id in ProviderId::ALL {
        let st = st.clone();
        handles.push(tauri::async_runtime::spawn_blocking(move || {
            let cfg = st.db.with(|c| repo::provider_config_get(c, id.as_str()))?;
            Ok::<_, AppError>(detect::detect(
                providers::provider(id),
                cfg.custom_path.as_deref(),
            ))
        }));
    }
    let mut out = Vec::new();
    for h in handles {
        out.push(h.await.map_err(|e| AppError::Process(e.to_string()))??);
    }
    Ok(out)
}

#[tauri::command]
pub async fn provider_config_set(
    state: State<'_, Arc<AppState>>,
    config: ProviderConfig,
) -> AppResult<ProviderConfig> {
    let id = ProviderId::parse(&config.provider)
        .ok_or_else(|| AppError::Validation("unknown provider".into()))?;
    let mut cfg = config;
    cfg.custom_path = cfg
        .custom_path
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty());
    if let Some(p) = &cfg.custom_path {
        let path = Path::new(p);
        if !path.is_absolute() || !path.is_file() {
            return Err(AppError::Validation(
                "the executable path must be an existing file".into(),
            ));
        }
    }
    crate::providers::check_launch_config(id, cfg.custom_path.as_deref(), &cfg.extra_args)
        .map_err(AppError::Validation)?;
    state.db.with(|c| repo::provider_config_set(c, &cfg))?;
    Ok(cfg)
}

// ───────────── Projects ─────────────

#[tauri::command]
pub async fn projects_list(state: State<'_, Arc<AppState>>) -> AppResult<Vec<Project>> {
    state.db.with(repo::project_list)
}

#[tauri::command]
pub async fn project_add(
    state: State<'_, Arc<AppState>>,
    path: String,
    name: Option<String>,
) -> AppResult<Project> {
    let st = state.inner().clone();
    blocking(move || {
        let p = PathBuf::from(path.trim());
        if !p.is_absolute() || !p.is_dir() {
            return Err(AppError::Validation("choose an existing folder".into()));
        }
        let canonical = dunce_canonical(&p);
        let name = name
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .or_else(|| {
                canonical
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "Project".into());
        st.db.with(|c| {
            repo::project_insert(
                c,
                &name.chars().take(200).collect::<String>(),
                &canonical.to_string_lossy(),
            )
        })
    })
    .await
}

/// Canonicalize without the Windows `\\?\` prefix.
fn dunce_canonical(p: &Path) -> PathBuf {
    let c = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = c.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => c,
    }
}

#[tauri::command]
pub async fn project_update(
    state: State<'_, Arc<AppState>>,
    id: String,
    name: Option<String>,
    instructions: Option<String>,
) -> AppResult<Project> {
    check_id(&id)?;
    if let Some(n) = &name
        && (n.trim().is_empty() || n.len() > 200)
    {
        return Err(AppError::Validation("name must be 1–200 characters".into()));
    }
    if instructions.as_ref().is_some_and(|i| i.len() > 100_000) {
        return Err(AppError::Validation("instructions are too long".into()));
    }
    state.db.with(|c| {
        repo::project_update(
            c,
            &id,
            name.as_deref().map(str::trim),
            instructions.as_deref(),
            None,
        )
    })
}

/// Removes the project from DevCorePilot. Files on disk are never touched.
#[tauri::command]
pub async fn project_remove(state: State<'_, Arc<AppState>>, id: String) -> AppResult<()> {
    check_id(&id)?;
    let running = state.db.with(|c| {
        repo::session_list(
            c,
            &SessionFilter {
                project_id: Some(id.clone()),
                ..Default::default()
            },
        )
    })?;
    if running.iter().any(|s| state.sessions.is_running(&s.id)) {
        return Err(AppError::Conflict(
            "stop this project's running sessions first".into(),
        ));
    }
    // The project's secrets leave the OS keychain first (their rows go with the project).
    crate::secrets::delete_for_project(&state.db, &*state.sessions.secret_store(), &id)?;
    state.db.with(|c| repo::project_delete(c, &id))
}

// ───────────── Sessions ─────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    #[serde(flatten)]
    record: SessionRecord,
    /// Owned by this app instance with a live PTY.
    live: bool,
}

fn view(state: &AppState, r: SessionRecord) -> SessionView {
    let live = state.sessions.is_running(&r.id);
    SessionView { record: r, live }
}

#[tauri::command]
pub async fn sessions_list(
    state: State<'_, Arc<AppState>>,
    filter: Option<SessionFilter>,
) -> AppResult<Vec<SessionView>> {
    let f = filter.unwrap_or_default();
    let rows = state.db.with(|c| repo::session_list(c, &f))?;
    Ok(rows.into_iter().map(|r| view(&state, r)).collect())
}

#[tauri::command]
pub async fn session_get(state: State<'_, Arc<AppState>>, id: String) -> AppResult<SessionView> {
    check_id(&id)?;
    let r = state.db.with(|c| repo::session_get(c, &id))?;
    Ok(view(&state, r))
}

#[tauri::command]
pub async fn session_create(
    state: State<'_, Arc<AppState>>,
    request: CreateSessionRequest,
) -> AppResult<SessionView> {
    if let Some(p) = &request.project_id {
        check_id(p)?;
    }
    let st = state.inner().clone();
    let r = blocking(move || st.sessions.create(request)).await?;
    Ok(view(&state, r))
}

#[tauri::command]
pub async fn session_resume(
    state: State<'_, Arc<AppState>>,
    id: String,
    cols: Option<u16>,
    rows: Option<u16>,
) -> AppResult<SessionView> {
    check_id(&id)?;
    let st = state.inner().clone();
    let r = blocking(move || st.sessions.resume(&id, cols, rows)).await?;
    Ok(view(&state, r))
}

#[tauri::command]
pub async fn session_stop(state: State<'_, Arc<AppState>>, id: String) -> AppResult<()> {
    check_id(&id)?;
    let st = state.inner().clone();
    blocking(move || st.sessions.stop(&id)).await
}

#[tauri::command]
pub async fn sessions_stop_all(state: State<'_, Arc<AppState>>) -> AppResult<usize> {
    let st = state.inner().clone();
    blocking(move || Ok(st.sessions.stop_all())).await
}

#[tauri::command]
pub async fn session_kill_orphan(state: State<'_, Arc<AppState>>, id: String) -> AppResult<()> {
    check_id(&id)?;
    let st = state.inner().clone();
    blocking(move || st.sessions.kill_orphan(&id)).await
}

#[tauri::command]
pub async fn session_rename(
    state: State<'_, Arc<AppState>>,
    id: String,
    name: String,
) -> AppResult<()> {
    check_id(&id)?;
    let n = name.trim();
    if n.is_empty() || n.len() > 200 {
        return Err(AppError::Validation("name must be 1–200 characters".into()));
    }
    state.db.with(|c| repo::session_rename(c, &id, n))
}

#[tauri::command]
pub async fn session_archive(
    state: State<'_, Arc<AppState>>,
    id: String,
    archived: bool,
) -> AppResult<()> {
    check_id(&id)?;
    state
        .db
        .with(|c| repo::session_set_archived(c, &id, archived))
}

/// Deletes DevCorePilot's record only; the provider's own transcript is never touched.
#[tauri::command]
pub async fn session_delete(state: State<'_, Arc<AppState>>, id: String) -> AppResult<()> {
    check_id(&id)?;
    if state.sessions.is_running(&id) {
        return Err(AppError::Conflict(
            "stop the session before deleting it".into(),
        ));
    }
    state.db.with(|c| repo::session_delete(c, &id))?;
    crate::pty::delete_saved_scrollback(&crate::pty::scrollback_dir(&state.data_dir), &id);
    Ok(())
}

/// A session's turns: measured from the documented events DevCorePilot saw, or, with `full`,
/// the whole Claude Code conversation from its transcript (estimated, undocumented format).
#[tauri::command]
pub async fn session_conversation(
    state: State<'_, Arc<AppState>>,
    id: String,
    full: Option<bool>,
) -> AppResult<crate::conversation::Conversation> {
    use crate::conversation::{self as conv, Conversation};
    check_id(&id)?;
    let st = state.inner().clone();
    blocking(move || {
        let rec = st.db.with(|c| repo::session_get(c, &id))?;
        let path = if rec.provider == ProviderId::ClaudeCode.as_str() {
            rec.provider_session_id
                .as_deref()
                .and_then(conv::claude_transcript_path)
        } else {
            None
        };
        if full.unwrap_or(false)
            && let Some((turns, truncated)) = path.as_deref().and_then(conv::from_claude_transcript)
        {
            return Ok(Conversation {
                turns,
                source: "transcript",
                measured: false,
                transcript_available: true,
                truncated,
            });
        }
        let events = st.db.with(|c| repo::event_list(c, Some(&id), 2000))?;
        let (turns, truncated) = conv::from_events(&events);
        Ok(Conversation {
            turns,
            source: "events",
            measured: true,
            transcript_available: path.is_some(),
            truncated,
        })
    })
    .await
}

/// The conversation of a Claude Code session started outside DevCorePilot, from its transcript
/// (estimated, undocumented format). Read only.
#[tauri::command]
pub async fn external_conversation(
    provider: String,
    provider_session_id: String,
) -> AppResult<crate::conversation::Conversation> {
    use crate::conversation::{self as conv, Conversation};
    if provider != ProviderId::ClaudeCode.as_str() {
        return Err(AppError::Validation(
            "only Claude Code conversations can be read".into(),
        ));
    }
    blocking(move || {
        let path = conv::claude_transcript_path(&provider_session_id)
            .ok_or_else(|| AppError::NotFound("conversation file".into()))?;
        let (turns, truncated) = conv::from_claude_transcript(&path)
            .ok_or_else(|| AppError::NotFound("conversation file".into()))?;
        Ok(Conversation {
            turns,
            source: "transcript",
            measured: false,
            transcript_available: true,
            truncated,
        })
    })
    .await
}

/// Subagents running now, per live session (documented Claude Code Subagent hooks).
#[tauri::command]
pub async fn sessions_subagents(
    state: State<'_, Arc<AppState>>,
) -> AppResult<std::collections::HashMap<String, Vec<String>>> {
    Ok(state.sessions.subagents())
}

/// Claude Code configuration of a project (documented locations, read only, no secret values).
#[tauri::command]
pub async fn project_claude_config(
    state: State<'_, Arc<AppState>>,
    id: String,
) -> AppResult<crate::claude_config::ClaudeConfig> {
    check_id(&id)?;
    let project = state.db.with(|c| repo::project_get(c, &id))?;
    blocking(move || {
        let user = std::env::var_os("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .or_else(|| providers::home_dir().map(|h| h.join(".claude")));
        Ok(crate::claude_config::read(
            Path::new(&project.path),
            user.as_deref(),
        ))
    })
    .await
}

#[tauri::command]
pub async fn session_events(
    state: State<'_, Arc<AppState>>,
    id: Option<String>,
    limit: Option<i64>,
) -> AppResult<Vec<repo::SessionEvent>> {
    if let Some(i) = &id {
        check_id(i)?;
    }
    state
        .db
        .with(|c| repo::event_list(c, id.as_deref(), limit.unwrap_or(200)))
}

#[tauri::command]
pub async fn session_submit_prompt(
    state: State<'_, Arc<AppState>>,
    id: String,
    text: String,
) -> AppResult<()> {
    check_id(&id)?;
    if text.trim().is_empty() || text.len() > 200_000 {
        return Err(AppError::Validation(
            "prompt must be non-empty and under 200 KB".into(),
        ));
    }
    let st = state.inner().clone();
    blocking(move || st.sessions.submit_prompt(&id, &text)).await
}

// ───────────── Terminal ─────────────

#[tauri::command]
pub fn terminal_attach(
    state: State<'_, Arc<AppState>>,
    id: String,
    channel: Channel<InvokeResponseBody>,
) -> AppResult<u64> {
    check_id(&id)?;
    state.sessions.attach(
        &id,
        Box::new(move |bytes| {
            let _ = channel.send(InvokeResponseBody::Raw(bytes.to_vec()));
        }),
    )
}

#[tauri::command]
pub fn terminal_detach(
    state: State<'_, Arc<AppState>>,
    id: String,
    subscription: u64,
) -> AppResult<()> {
    check_id(&id)?;
    state.sessions.detach(&id, subscription);
    Ok(())
}

#[tauri::command]
pub fn terminal_write(state: State<'_, Arc<AppState>>, id: String, data: String) -> AppResult<()> {
    check_id(&id)?;
    if data.len() > 1024 * 1024 {
        return Err(AppError::Validation("input too large".into()));
    }
    state.sessions.write(&id, data.as_bytes())
}

#[tauri::command]
pub fn terminal_resize(
    state: State<'_, Arc<AppState>>,
    id: String,
    cols: u16,
    rows: u16,
) -> AppResult<()> {
    check_id(&id)?;
    state.sessions.resize(&id, cols, rows)
}

// ───────────── Git ─────────────

/// Git commands only operate on registered projects or on worktrees of registered projects.
fn authorize_repo(
    state: &AppState,
    project_id: &str,
    worktree: Option<&str>,
) -> AppResult<PathBuf> {
    check_id(project_id)?;
    let p = state.db.with(|c| repo::project_get(c, project_id))?;
    let root = PathBuf::from(&p.path);
    match worktree {
        None => Ok(root),
        Some(w) => {
            let wanted = w;
            git::worktrees(&root)?
                .into_iter()
                .find(|x| crate::git::same_location(&x.path, wanted))
                .map(|x| PathBuf::from(x.path))
                .ok_or_else(|| {
                    AppError::Validation("path is not a worktree of this project".into())
                })
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitOverview {
    is_repo: bool,
    status: Option<git::GitStatus>,
    branches: Vec<git::Branch>,
    worktrees: Vec<git::Worktree>,
}

#[tauri::command]
pub async fn git_overview(
    state: State<'_, Arc<AppState>>,
    project_id: String,
    worktree: Option<String>,
) -> AppResult<GitOverview> {
    let st = state.inner().clone();
    blocking(move || {
        let path = authorize_repo(&st, &project_id, worktree.as_deref())?;
        if !git::is_repo(&path) {
            return Ok(GitOverview {
                is_repo: false,
                status: None,
                branches: vec![],
                worktrees: vec![],
            });
        }
        Ok(GitOverview {
            is_repo: true,
            status: Some(git::status(&path)?),
            branches: git::branches(&path).unwrap_or_default(),
            worktrees: git::worktrees(&path).unwrap_or_default(),
        })
    })
    .await
}

#[tauri::command]
pub async fn git_diff(
    state: State<'_, Arc<AppState>>,
    project_id: String,
    worktree: Option<String>,
    file: Option<String>,
    staged: bool,
) -> AppResult<String> {
    let st = state.inner().clone();
    blocking(move || {
        let path = authorize_repo(&st, &project_id, worktree.as_deref())?;
        let d = git::diff(&path, file.as_deref(), staged)?;
        // `git diff` ignores untracked files: show their content as an added file.
        match file.as_deref() {
            Some(f) if d.is_empty() && !staged => git::untracked_diff(&path, f).or(Ok(d)),
            _ => Ok(d),
        }
    })
    .await
}

#[tauri::command]
pub async fn git_log(
    state: State<'_, Arc<AppState>>,
    project_id: String,
    worktree: Option<String>,
    limit: Option<u32>,
) -> AppResult<Vec<git::Commit>> {
    let st = state.inner().clone();
    blocking(move || {
        let path = authorize_repo(&st, &project_id, worktree.as_deref())?;
        git::log(&path, limit.unwrap_or(50))
    })
    .await
}

#[tauri::command]
pub async fn git_checkout(
    state: State<'_, Arc<AppState>>,
    project_id: String,
    worktree: Option<String>,
    branch: String,
) -> AppResult<()> {
    let st = state.inner().clone();
    blocking(move || {
        let path = authorize_repo(&st, &project_id, worktree.as_deref())?;
        git::checkout(&path, &branch)
    })
    .await
}

/// Create a worktree next to the repository: `<parent>/<repo>.worktrees/<branch>`.
#[tauri::command]
pub async fn git_worktree_add(
    state: State<'_, Arc<AppState>>,
    project_id: String,
    branch: String,
    create_branch: bool,
    base: Option<String>,
) -> AppResult<String> {
    let st = state.inner().clone();
    blocking(move || {
        let root = authorize_repo(&st, &project_id, None)?;
        git::validate_branch(&root, &branch)?;
        let repo_name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "repo".into());
        let safe: String = branch.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '-' }).collect();
        let parent = root.parent().ok_or_else(|| AppError::Validation("repository has no parent folder".into()))?;
        let target = parent.join(format!("{repo_name}.worktrees")).join(safe);
        // The branch the worktree starts from is its proposed merge target (TD-024).
        let base_branch = match &base {
            Some(b) => Some(b.clone()),
            None if create_branch => git::status(&root)?.branch,
            None => None,
        };
        git::worktree_add(&root, &target, &branch, create_branch, base.as_deref())?;
        let t = target.to_string_lossy().into_owned();
        st.db.with(|c| {
            // A row left by an earlier worktree at the same place must not keep its old base.
            repo::worktree_forget(c, &project_id, &t)?;
            c.execute(
                "INSERT OR IGNORE INTO git_worktrees (id, project_id, path, branch, created_at, base_branch) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![crate::db::new_id(), project_id, t, branch, crate::db::now(), base_branch],
            )?;
            Ok(())
        })?;
        Ok(t)
    })
    .await
}

#[tauri::command]
pub async fn git_worktree_remove(
    state: State<'_, Arc<AppState>>,
    project_id: String,
    path: String,
    delete_branch: Option<bool>,
) -> AppResult<WorktreeRemoved> {
    let st = state.inner().clone();
    blocking(move || {
        let root = authorize_repo(&st, &project_id, None)?;
        let live = st.db.with(|c| {
            repo::session_list(
                c,
                &SessionFilter {
                    project_id: Some(project_id.clone()),
                    ..Default::default()
                },
            )
        })?;
        if live
            .iter()
            .any(|s| st.sessions.is_running(&s.id) && crate::git::same_location(&s.cwd, &path))
        {
            return Err(AppError::Conflict(
                "a running session uses this worktree".into(),
            ));
        }
        let branch = git::worktrees(&root)?
            .into_iter()
            .find(|w| crate::git::same_location(&w.path, &path))
            .and_then(|w| w.branch);
        git::worktree_remove(&root, Path::new(&path))?;
        st.db
            .with(|c| repo::worktree_forget(c, &project_id, &path))?;
        // `git branch -d` refuses an unmerged branch: report it, the worktree is already removed.
        match (delete_branch.unwrap_or(false), branch) {
            (true, Some(b)) => Ok(match git::branch_delete(&root, &b) {
                Ok(()) => WorktreeRemoved {
                    branch_deleted: true,
                    branch_message: None,
                },
                Err(e) => WorktreeRemoved {
                    branch_deleted: false,
                    branch_message: Some(e.to_string()),
                },
            }),
            _ => Ok(WorktreeRemoved {
                branch_deleted: false,
                branch_message: None,
            }),
        }
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeRemoved {
    branch_deleted: bool,
    branch_message: Option<String>,
}

// ───────────── Changes, commit and merge of a worktree (A.6, TD-024) ─────────────
// Each command is one explicit user action confirmed in the UI; nothing here runs by itself.

#[tauri::command]
pub async fn git_stage(
    state: State<'_, Arc<AppState>>,
    project_id: String,
    worktree: Option<String>,
    paths: Vec<String>,
    staged: bool,
) -> AppResult<()> {
    let st = state.inner().clone();
    blocking(move || {
        let path = authorize_repo(&st, &project_id, worktree.as_deref())?;
        if staged {
            git::stage(&path, &paths)
        } else {
            git::unstage(&path, &paths)
        }
    })
    .await
}

#[tauri::command]
pub async fn git_commit(
    state: State<'_, Arc<AppState>>,
    project_id: String,
    worktree: Option<String>,
    message: String,
) -> AppResult<String> {
    let st = state.inner().clone();
    blocking(move || {
        let path = authorize_repo(&st, &project_id, worktree.as_deref())?;
        git::commit(&path, &message)
    })
    .await
}

#[tauri::command]
pub async fn git_discard(
    state: State<'_, Arc<AppState>>,
    project_id: String,
    worktree: Option<String>,
    file: String,
) -> AppResult<()> {
    let st = state.inner().clone();
    blocking(move || {
        let path = authorize_repo(&st, &project_id, worktree.as_deref())?;
        git::discard(&path, &file)
    })
    .await
}

/// Worktree path, its branch and the base it merges into (recorded at creation, otherwise the
/// branch checked out in the main folder).
fn worktree_merge_target(
    st: &AppState,
    project_id: &str,
    worktree: &str,
) -> AppResult<(PathBuf, PathBuf, String, String)> {
    let root = authorize_repo(st, project_id, None)?;
    let wt = authorize_repo(st, project_id, Some(worktree))?;
    if crate::git::same_location(&root.to_string_lossy(), &wt.to_string_lossy()) {
        return Err(AppError::Validation(
            "this is the main folder, not a worktree".into(),
        ));
    }
    let branch = git::status(&wt)?
        .branch
        .ok_or_else(|| AppError::Conflict("the worktree is on a detached HEAD".into()))?;
    let recorded: Option<String> = st.db.with(|c| {
        let mut q =
            c.prepare("SELECT path, base_branch FROM git_worktrees WHERE project_id = ?1")?;
        let rows = q.query_map([project_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?;
        let mut found = None;
        for row in rows {
            let (p, b) = row?;
            if crate::git::same_location(&p, worktree) {
                found = b;
            }
        }
        Ok(found)
    })?;
    let base = match recorded.filter(|b| git::branch_exists(&root, b)) {
        Some(b) => b,
        None => git::status(&root)?
            .branch
            .ok_or_else(|| AppError::Conflict("the main folder is on a detached HEAD".into()))?,
    };
    if base == branch {
        return Err(AppError::Validation(
            "the worktree is on its base branch".into(),
        ));
    }
    Ok((root, wt, branch, base))
}

#[tauri::command]
pub async fn git_merge_info(
    state: State<'_, Arc<AppState>>,
    project_id: String,
    worktree: String,
) -> AppResult<git::MergeInfo> {
    let st = state.inner().clone();
    blocking(move || {
        let (root, wt, branch, base) = worktree_merge_target(&st, &project_id, &worktree)?;
        git::merge_info(&root, &wt, &branch, &base)
    })
    .await
}

/// Files changed in more than one working folder of the project's repository, and the conflicts
/// git predicts between them (B.3). Read-only for the folders, the index and the refs.
#[tauri::command]
pub async fn git_overlaps(
    state: State<'_, Arc<AppState>>,
    project_id: String,
) -> AppResult<git::OverlapReport> {
    let st = state.inner().clone();
    blocking(move || {
        let root = authorize_repo(&st, &project_id, None)?;
        if !git::is_repo(&root) {
            return Ok(git::OverlapReport::default());
        }
        git::overlaps(&root)
    })
    .await
}

/// Merges the worktree's branch into its base in the main folder, after the user confirmed the
/// exact branch names shown by `git_merge_info` (they are checked again here).
#[tauri::command]
pub async fn git_merge(
    state: State<'_, Arc<AppState>>,
    project_id: String,
    worktree: String,
    branch: String,
    base: String,
) -> AppResult<git::MergeOutcome> {
    let st = state.inner().clone();
    blocking(move || {
        let (root, wt, b, base_now) = worktree_merge_target(&st, &project_id, &worktree)?;
        if b != branch || base_now != base {
            return Err(AppError::Conflict(
                "the branches changed since you confirmed; review the merge again".into(),
            ));
        }
        git::merge(&root, &wt, &branch, &base)
    })
    .await
}

// ───────────── Codex hooks (opt-in, TD-025) ─────────────

fn codex_home_and_exe() -> AppResult<(PathBuf, PathBuf)> {
    let home = crate::providers::codex::codex_home()
        .ok_or_else(|| AppError::NotFound("Codex home folder not found".into()))?;
    let exe = std::env::current_exe()?;
    Ok((home, exe))
}

#[tauri::command]
pub async fn codex_hooks_status() -> AppResult<crate::codex_hooks::HooksStatus> {
    blocking(move || {
        let (home, exe) = codex_home_and_exe()?;
        Ok(crate::codex_hooks::status(&home, &exe))
    })
    .await
}

/// Adds DevCorePilot's hooks to `~/.codex/hooks.json` after the user asked for it. Codex then
/// lists them in `/hooks` and runs them only once the user trusts them there.
#[tauri::command]
pub async fn codex_hooks_install() -> AppResult<crate::codex_hooks::HooksStatus> {
    blocking(move || {
        let (home, exe) = codex_home_and_exe()?;
        crate::codex_hooks::install(&home, &exe)?;
        Ok(crate::codex_hooks::status(&home, &exe))
    })
    .await
}

#[tauri::command]
pub async fn codex_hooks_uninstall() -> AppResult<crate::codex_hooks::HooksStatus> {
    blocking(move || {
        let (home, exe) = codex_home_and_exe()?;
        crate::codex_hooks::uninstall(&home)?;
        Ok(crate::codex_hooks::status(&home, &exe))
    })
    .await
}

// ───────────── Secret vault (A.8, TD-026) ─────────────
// Values go to the OS keychain and are never returned to the UI.

#[tauri::command]
pub async fn secrets_list(
    state: State<'_, Arc<AppState>>,
) -> AppResult<Vec<crate::secrets::SecretInfo>> {
    state.db.with(crate::secrets::list)
}

#[tauri::command]
pub async fn secret_save(
    state: State<'_, Arc<AppState>>,
    project_id: Option<String>,
    name: String,
    value: String,
    note: Option<String>,
) -> AppResult<crate::secrets::SecretInfo> {
    if let Some(p) = &project_id {
        check_id(p)?;
        state.db.with(|c| repo::project_get(c, p))?;
    }
    let st = state.inner().clone();
    blocking(move || {
        crate::secrets::save(
            &st.db,
            &*st.sessions.secret_store(),
            project_id.as_deref(),
            name.trim(),
            &value,
            note.as_deref(),
        )
    })
    .await
}

#[tauri::command]
pub async fn secret_delete(state: State<'_, Arc<AppState>>, id: String) -> AppResult<()> {
    check_id(&id)?;
    let st = state.inner().clone();
    blocking(move || crate::secrets::delete(&st.db, &*st.sessions.secret_store(), &id)).await
}

/// Shells installed on this computer (B.5), the default one first.
#[tauri::command]
pub async fn shells_list() -> AppResult<Vec<crate::providers::shell::ShellInfo>> {
    blocking(|| Ok(crate::providers::shell::available())).await
}
