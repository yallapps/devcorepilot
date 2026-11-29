//! Tauri commands for the AI memory (Lot A.2, opt-in with explicit consent).

use crate::commands::check_id;
use crate::db::repo;
use crate::error::{AppError, AppResult};
use crate::memory::{self, AiMemory, MemoryFilter, MemoryPatch, NoteInput};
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMemoryStatus {
    enabled: bool,
    consent_at: Option<String>,
    auto: bool,
    inject: bool,
    mcp: bool,
    count: i64,
    pending_backfill: usize,
}

fn status(st: &AppState) -> AppResult<AiMemoryStatus> {
    let get = |k: &str| st.db.with(|c| repo::setting_get(c, k)).ok().flatten();
    Ok(AiMemoryStatus {
        enabled: memory::ai_enabled(&st.db),
        consent_at: get("memory.ai.consentAt").and_then(|v| v.as_str().map(String::from)),
        auto: get("memory.ai.auto")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        inject: get("memory.ai.inject")
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        mcp: get("memory.mcp").and_then(|v| v.as_bool()).unwrap_or(true),
        count: st
            .db
            .with(|c| Ok(c.query_row("SELECT COUNT(*) FROM ai_memories", [], |r| r.get(0))?))?,
        pending_backfill: st
            .db
            .with(|c| memory::backfill_candidates(c, None, 200))?
            .len(),
    })
}

#[tauri::command]
pub async fn ai_memory_status(state: State<'_, Arc<AppState>>) -> AppResult<AiMemoryStatus> {
    let st = state.inner().clone();
    blocking(move || status(&st)).await
}

/// Turn AI memory on (only with explicit consent, recorded with its date) or off (consent is
/// withdrawn, so turning it on again asks again).
#[tauri::command]
pub async fn ai_memory_set_enabled(
    state: State<'_, Arc<AppState>>,
    enabled: bool,
    consent: bool,
) -> AppResult<AiMemoryStatus> {
    if enabled && !consent {
        return Err(AppError::Validation(
            "AI memory needs your explicit consent".into(),
        ));
    }
    let st = state.inner().clone();
    blocking(move || {
        st.db.with(|c| {
            repo::setting_set(c, "memory.ai.enabled", &serde_json::json!(enabled))?;
            let at = if enabled {
                serde_json::json!(chrono::Utc::now().to_rfc3339())
            } else {
                serde_json::Value::Null
            };
            repo::setting_set(c, "memory.ai.consentAt", &at)
        })?;
        status(&st)
    })
    .await
}

#[tauri::command]
pub async fn ai_memories_list(
    state: State<'_, Arc<AppState>>,
    filter: Option<MemoryFilter>,
) -> AppResult<Vec<AiMemory>> {
    let f = filter.unwrap_or_default();
    state.db.with(|c| memory::list(c, &f))
}

#[tauri::command]
pub async fn ai_memory_for_session(
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> AppResult<Option<AiMemory>> {
    check_id(&session_id)?;
    state.db.with(|c| memory::for_session(c, &session_id))
}

#[tauri::command]
pub async fn ai_memory_update(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
    patch: MemoryPatch,
) -> AppResult<AiMemory> {
    check_id(&id)?;
    let m = state.db.with(|c| memory::update(c, &id, patch))?;
    let _ = app.emit("memory-updated", ());
    Ok(m)
}

#[tauri::command]
pub async fn ai_memory_delete(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> AppResult<()> {
    check_id(&id)?;
    state.db.with(|c| memory::delete(c, &id))?;
    let _ = app.emit("memory-updated", ());
    Ok(())
}

/// A note written by the user ("remember this"); no provider involved.
#[tauri::command]
pub async fn ai_memory_note(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    note: NoteInput,
) -> AppResult<AiMemory> {
    if let Some(p) = &note.project_id {
        check_id(p)?;
    }
    let m = state.db.with(|c| memory::create_note(c, note))?;
    let _ = app.emit("memory-updated", ());
    Ok(m)
}

#[tauri::command]
pub async fn ai_memory_markdown(state: State<'_, Arc<AppState>>, id: String) -> AppResult<String> {
    check_id(&id)?;
    state
        .db
        .with(|c| memory::get(c, &id).map(|m| memory::markdown(&m)))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryPreview {
    text: String,
    count: usize,
}

/// Exactly what a new session in this project / folder would receive (shown before launch).
#[tauri::command]
pub async fn ai_memory_preview(
    state: State<'_, Arc<AppState>>,
    project_id: Option<String>,
    cwd: String,
) -> AppResult<Option<MemoryPreview>> {
    if !memory::inject_enabled(&state.db) {
        return Ok(None);
    }
    Ok(state
        .db
        .with(|c| memory::context_for(c, project_id.as_deref(), &cwd))?
        .map(|(text, count)| MemoryPreview { text, count }))
}

/// Summarize one session now (its conversation goes to its provider, with the user's account).
#[tauri::command]
pub async fn ai_memory_summarize(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> AppResult<AiMemory> {
    check_id(&session_id)?;
    let st = state.inner().clone();
    let m = blocking(move || memory::summarize_session(&st.db, &st.data_dir, &session_id)).await?;
    let _ = app.emit("memory-updated", ());
    Ok(m)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BackfillProgress {
    done: usize,
    total: usize,
    failed: usize,
    finished: bool,
    stopped_reason: Option<String>,
}

/// Catch-up: summarize past sessions that have no memory, one at a time, in the background.
/// Stops when a quota window reaches the automatic limit. Returns how many are queued.
#[tauri::command]
pub async fn ai_memory_backfill(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    project_id: Option<String>,
    limit: Option<i64>,
) -> AppResult<usize> {
    if !memory::ai_enabled(&state.db) {
        return Err(AppError::Conflict("AI memory is off".into()));
    }
    let st = state.inner().clone();
    let ids = st
        .db
        .with(|c| memory::backfill_candidates(c, project_id.as_deref(), limit.unwrap_or(20)))?;
    let total = ids.len();
    std::thread::spawn(move || {
        let (mut done, mut failed) = (0, 0);
        let mut stopped_reason = None;
        for id in ids {
            let now = chrono::Utc::now().timestamp();
            if let Some((p, _)) = st
                .db
                .with(|c| crate::usage::quota_current(c, now))
                .ok()
                .and_then(|q| q.max_used())
                .filter(|(p, _)| *p >= memory::AUTO_MAX_QUOTA_PCT)
            {
                stopped_reason = Some(format!("paused: a usage window is at {p:.0}%"));
                break;
            }
            if !memory::ai_enabled(&st.db) {
                stopped_reason = Some("AI memory was turned off".into());
                break;
            }
            match memory::summarize_session(&st.db, &st.data_dir, &id) {
                Ok(_) => done += 1,
                Err(e) => {
                    failed += 1;
                    log::warn!("memory catch-up failed for {id}: {e}");
                }
            }
            let _ = app.emit("memory-updated", ());
            let _ = app.emit(
                "memory-backfill",
                BackfillProgress {
                    done,
                    total,
                    failed,
                    finished: false,
                    stopped_reason: None,
                },
            );
        }
        let _ = app.emit(
            "memory-backfill",
            BackfillProgress {
                done,
                total,
                failed,
                finished: true,
                stopped_reason,
            },
        );
    });
    Ok(total)
}
