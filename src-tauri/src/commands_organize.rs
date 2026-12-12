//! Tauri commands for organization (Lot A.4).

use crate::commands::check_id;
use crate::db::repo::{self, SessionRecord};
use crate::error::{AppError, AppResult};
use crate::organize::{
    self, Editor, Group, GroupPatch, ScheduledPrompt, SearchHit, SessionTemplate,
};
use crate::state::AppState;
use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Process(e.to_string()))?
}

fn updated(app: &AppHandle, rec: &SessionRecord) {
    let _ = app.emit("session-updated", rec);
}

#[tauri::command]
pub async fn groups_list(state: State<'_, Arc<AppState>>) -> AppResult<Vec<Group>> {
    state.db.with(organize::group_list)
}

#[tauri::command]
pub async fn group_create(
    state: State<'_, Arc<AppState>>,
    name: String,
    parent_id: Option<String>,
    color: Option<String>,
) -> AppResult<Group> {
    if let Some(p) = &parent_id {
        check_id(p)?;
    }
    state
        .db
        .with(|c| organize::group_create(c, &name, parent_id.as_deref(), color))
}

#[tauri::command]
pub async fn group_update(
    state: State<'_, Arc<AppState>>,
    id: String,
    patch: GroupPatch,
) -> AppResult<Group> {
    check_id(&id)?;
    state.db.with(|c| organize::group_update(c, &id, patch))
}

#[tauri::command]
pub async fn group_delete(state: State<'_, Arc<AppState>>, id: String) -> AppResult<()> {
    check_id(&id)?;
    state.db.with(|c| organize::group_delete(c, &id))
}

#[tauri::command]
pub async fn session_set_group(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
    group_id: Option<String>,
) -> AppResult<SessionRecord> {
    check_id(&id)?;
    let rec = state
        .db
        .with(|c| organize::session_set_group(c, &id, group_id.as_deref()))?;
    updated(&app, &rec);
    Ok(rec)
}

#[tauri::command]
pub async fn session_set_pinned(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
    pinned: bool,
) -> AppResult<SessionRecord> {
    check_id(&id)?;
    let rec = state
        .db
        .with(|c| organize::session_set_pinned(c, &id, pinned))?;
    updated(&app, &rec);
    Ok(rec)
}

#[tauri::command]
pub async fn session_set_color(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
    color: Option<String>,
) -> AppResult<SessionRecord> {
    check_id(&id)?;
    let rec = state
        .db
        .with(|c| organize::session_set_color(c, &id, color))?;
    updated(&app, &rec);
    Ok(rec)
}

#[tauri::command]
pub async fn templates_list(state: State<'_, Arc<AppState>>) -> AppResult<Vec<SessionTemplate>> {
    state.db.with(organize::template_list)
}

#[tauri::command]
pub async fn template_save(
    state: State<'_, Arc<AppState>>,
    template: SessionTemplate,
) -> AppResult<SessionTemplate> {
    state.db.with(|c| organize::template_save(c, template))
}

#[tauri::command]
pub async fn template_delete(state: State<'_, Arc<AppState>>, id: String) -> AppResult<()> {
    check_id(&id)?;
    state.db.with(|c| organize::template_delete(c, &id))
}

#[tauri::command]
pub async fn schedule_create(
    state: State<'_, Arc<AppState>>,
    session_id: String,
    body: String,
    run_at: String,
    repeat: String,
) -> AppResult<ScheduledPrompt> {
    check_id(&session_id)?;
    state.db.with(|c| {
        organize::schedule_create(c, &session_id, &body, &run_at, &repeat, chrono::Utc::now())
    })
}

#[tauri::command]
pub async fn schedule_list(
    state: State<'_, Arc<AppState>>,
    session_id: Option<String>,
) -> AppResult<Vec<ScheduledPrompt>> {
    if let Some(s) = &session_id {
        check_id(s)?;
    }
    state
        .db
        .with(|c| organize::schedule_list(c, session_id.as_deref()))
}

#[tauri::command]
pub async fn schedule_cancel(state: State<'_, Arc<AppState>>, id: String) -> AppResult<()> {
    check_id(&id)?;
    state.db.with(|c| organize::schedule_cancel(c, &id))
}

#[tauri::command]
pub async fn global_search(
    state: State<'_, Arc<AppState>>,
    query: String,
    limit: Option<i64>,
) -> AppResult<Vec<SearchHit>> {
    let st = state.inner().clone();
    blocking(move || {
        st.db
            .with(|c| organize::search(c, &query, limit.unwrap_or(20)))
    })
    .await
}

#[tauri::command]
pub async fn session_export_markdown(
    state: State<'_, Arc<AppState>>,
    id: String,
) -> AppResult<String> {
    check_id(&id)?;
    state.db.with(|c| organize::session_markdown(c, &id))
}

/// Write the Markdown export to a file the user chose in the save dialog.
#[tauri::command]
pub async fn session_export_file(
    state: State<'_, Arc<AppState>>,
    id: String,
    path: String,
) -> AppResult<()> {
    check_id(&id)?;
    let p = std::path::PathBuf::from(&path);
    if !p.is_absolute() || !p.parent().is_some_and(|d| d.is_dir()) {
        return Err(AppError::Validation(
            "choose a file in an existing folder".into(),
        ));
    }
    if p.extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .as_deref()
        != Some("md")
    {
        return Err(AppError::Validation("the file must end with .md".into()));
    }
    let md = state.db.with(|c| organize::session_markdown(c, &id))?;
    std::fs::write(p, md)?;
    Ok(())
}

#[tauri::command]
pub async fn editors_list() -> AppResult<Vec<Editor>> {
    blocking(|| Ok(organize::detect_editors())).await
}

/// Open a registered project folder or a session folder in an editor.
#[tauri::command]
pub async fn open_in_editor(
    state: State<'_, Arc<AppState>>,
    editor: String,
    path: String,
) -> AppResult<()> {
    let known = state.db.with(|c| {
        let projects = repo::project_list(c)?;
        let in_sessions: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE cwd = ?1 OR worktree_path = ?1)",
            [&path],
            |r| r.get(0),
        )?;
        Ok(in_sessions
            || projects.iter().any(|p| {
                crate::discovery::same_path(&p.path, &path) || inside_folder(&p.path, &path)
            }))
    })?;
    if !known {
        return Err(AppError::Validation(
            "only project and session folders can be opened".into(),
        ));
    }
    blocking(move || organize::open_in_editor(&editor, &path)).await
}

/// An existing file or folder inside `folder`, links and `..` resolved (a project's own files).
fn inside_folder(folder: &str, path: &str) -> bool {
    match (std::fs::canonicalize(folder), std::fs::canonicalize(path)) {
        (Ok(f), Ok(p)) => p != f && p.starts_with(&f),
        _ => false,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastResult {
    session_id: String,
    /// `queued` | `refused`
    outcome: &'static str,
    message: Option<String>,
}

/// Add one prompt to the queue of several sessions, flagged for turn-end delivery (Claude Code,
/// documented Stop hook — TD-023). Nothing is typed into a terminal: otherwise the user
/// sends each queued prompt from its panel.
#[tauri::command]
pub async fn broadcast_prompt(
    state: State<'_, Arc<AppState>>,
    session_ids: Vec<String>,
    text: String,
) -> AppResult<Vec<BroadcastResult>> {
    if text.trim().is_empty() || text.len() > 20_000 {
        return Err(AppError::Validation(
            "the prompt must be non-empty and under 20,000 characters".into(),
        ));
    }
    if session_ids.is_empty() || session_ids.len() > 50 {
        return Err(AppError::Validation(
            "choose between 1 and 50 sessions".into(),
        ));
    }
    for id in &session_ids {
        check_id(id)?;
    }
    let st = state.inner().clone();
    blocking(move || {
        Ok(session_ids
            .into_iter()
            .map(|id| {
                match st.db.with(|c| {
                    crate::features::queue_add_auto(c, &id, &text)?;
                    repo::event_insert(
                        c,
                        &id,
                        "broadcast_prompt_queued",
                        Some(&repo::truncate(&text, 200)),
                    )
                }) {
                    Ok(()) => BroadcastResult {
                        session_id: id,
                        outcome: "queued",
                        message: None,
                    },
                    Err(e) => BroadcastResult {
                        session_id: id,
                        outcome: "refused",
                        message: Some(e.to_string()),
                    },
                }
            })
            .collect())
    })
    .await
}
