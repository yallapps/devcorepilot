//! Commands for prompt library, queue, project memory, analytics and handoff.

use crate::commands::check_id;
use crate::db::repo;
use crate::error::{AppError, AppResult};
use crate::features::{
    self, MemoryEntry, MemoryInput, PromptInput, PromptTemplate, QueueItem, UsageSummary,
};
use crate::git;
use crate::providers::{self, ProviderId};
use crate::state::AppState;
use std::path::Path;
use std::sync::Arc;
use tauri::State;

// ───────────── Prompt library ─────────────

#[tauri::command]
pub async fn prompts_list(state: State<'_, Arc<AppState>>) -> AppResult<Vec<PromptTemplate>> {
    state.db.with(features::prompt_list)
}

#[tauri::command]
pub async fn prompt_save(
    state: State<'_, Arc<AppState>>,
    prompt: PromptInput,
) -> AppResult<PromptTemplate> {
    if let Some(id) = &prompt.id {
        check_id(id)?;
    }
    if let Some(pid) = &prompt.project_id {
        check_id(pid)?;
    }
    state.db.with(|c| features::prompt_save(c, prompt))
}

#[tauri::command]
pub async fn prompt_delete(state: State<'_, Arc<AppState>>, id: String) -> AppResult<()> {
    check_id(&id)?;
    state.db.with(|c| features::prompt_delete(c, &id))
}

// ───────────── Prompt queue ─────────────

#[tauri::command]
pub async fn queue_list(
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> AppResult<Vec<QueueItem>> {
    check_id(&session_id)?;
    state.db.with(|c| features::queue_list(c, &session_id))
}

#[tauri::command]
pub async fn queue_add(
    state: State<'_, Arc<AppState>>,
    session_id: String,
    body: String,
) -> AppResult<QueueItem> {
    check_id(&session_id)?;
    state.db.with(|c| {
        repo::session_get(c, &session_id)?;
        features::queue_add(c, &session_id, &body)
    })
}

#[tauri::command]
pub async fn queue_update(
    state: State<'_, Arc<AppState>>,
    id: String,
    body: String,
) -> AppResult<()> {
    check_id(&id)?;
    state.db.with(|c| features::queue_update(c, &id, &body))
}

#[tauri::command]
pub async fn queue_remove(state: State<'_, Arc<AppState>>, id: String) -> AppResult<()> {
    check_id(&id)?;
    state.db.with(|c| features::queue_remove(c, &id))
}

#[tauri::command]
pub async fn queue_reorder(
    state: State<'_, Arc<AppState>>,
    session_id: String,
    ordered_ids: Vec<String>,
) -> AppResult<()> {
    check_id(&session_id)?;
    for id in &ordered_ids {
        check_id(id)?;
    }
    state
        .db
        .with_tx(|tx| features::queue_reorder(tx, &session_id, &ordered_ids))
}

/// Send the next pending prompt. The session manager refuses unless the agent is in a
/// measured Ready state, so a queued prompt can never answer a permission prompt.
#[tauri::command]
pub async fn queue_send_next(
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> AppResult<Option<QueueItem>> {
    check_id(&session_id)?;
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Some((pct, resets_at)) =
            crate::usage::paused_by_ceiling(&st.db, chrono::Utc::now().timestamp())
        {
            let at = chrono::DateTime::from_timestamp(resets_at, 0)
                .map(|d| d.with_timezone(&chrono::Local).format("%a %H:%M").to_string())
                .unwrap_or_default();
            return Err(AppError::Conflict(format!(
                "usage ceiling reached ({pct:.0}% used): queued prompts are paused until the window resets ({at})"
            )));
        }
        let Some(item) = st.db.with(|c| features::queue_next(c, &session_id))? else {
            return Ok(None);
        };
        // Claimed before it is typed: a turn end at the same moment cannot send it too.
        if !st.db.with(|c| features::queue_mark_sent(c, &item.id))? {
            return Ok(None);
        }
        if let Err(e) = st.sessions.submit_prompt(&session_id, &item.body) {
            let _ = st.db.with(|c| features::queue_requeue(c, &item.id));
            return Err(e);
        }
        st.db.with(|c| {
            repo::event_insert(
                c,
                &session_id,
                "queue_prompt_sent",
                Some(&repo::truncate(&item.body, 200)),
            )
        })?;
        Ok(Some(item))
    })
    .await
    .map_err(|e| AppError::Process(e.to_string()))?
}

// ───────────── Project memory ─────────────

#[tauri::command]
pub async fn memory_list(
    state: State<'_, Arc<AppState>>,
    project_id: String,
) -> AppResult<Vec<MemoryEntry>> {
    check_id(&project_id)?;
    state.db.with(|c| features::memory_list(c, &project_id))
}

#[tauri::command]
pub async fn memory_save(
    state: State<'_, Arc<AppState>>,
    entry: MemoryInput,
) -> AppResult<MemoryEntry> {
    check_id(&entry.project_id)?;
    if let Some(id) = &entry.id {
        check_id(id)?;
    }
    state.db.with(|c| features::memory_save(c, entry))
}

#[tauri::command]
pub async fn memory_delete(state: State<'_, Arc<AppState>>, id: String) -> AppResult<()> {
    check_id(&id)?;
    state.db.with(|c| features::memory_delete(c, &id))
}

#[tauri::command]
pub async fn memory_export(
    state: State<'_, Arc<AppState>>,
    project_id: String,
) -> AppResult<String> {
    check_id(&project_id)?;
    state.db.with(|c| {
        let p = repo::project_get(c, &project_id)?;
        Ok(features::memory_markdown(
            &p.name,
            &features::memory_list(c, &project_id)?,
        ))
    })
}

/// Write the memory export to a file the user picked in the native save dialog.
#[tauri::command]
pub async fn memory_export_file(
    state: State<'_, Arc<AppState>>,
    project_id: String,
    path: String,
) -> AppResult<()> {
    check_id(&project_id)?;
    let target = Path::new(&path);
    let ext_ok = target
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("txt"));
    if !target.is_absolute()
        || !ext_ok
        || !target.parent().is_some_and(|p| p.is_dir())
        || target.is_dir()
    {
        return Err(AppError::Validation(
            "choose a .md file in an existing folder".into(),
        ));
    }
    let md = state.db.with(|c| {
        let p = repo::project_get(c, &project_id)?;
        Ok(features::memory_markdown(
            &p.name,
            &features::memory_list(c, &project_id)?,
        ))
    })?;
    std::fs::write(target, md)?;
    Ok(())
}

// ───────────── Analytics ─────────────

#[tauri::command]
pub async fn usage_summary(state: State<'_, Arc<AppState>>, days: i64) -> AppResult<UsageSummary> {
    let running = state.sessions.running_ids().len() as i64;
    state.db.with(|c| features::usage_summary(c, days, running))
}

// ───────────── Cross-agent handoff ─────────────

/// Build an editable handoff package from information DevCorePilot can actually observe.
/// It never claims to carry the provider's internal context.
#[tauri::command]
pub async fn handoff_draft(
    state: State<'_, Arc<AppState>>,
    session_id: String,
) -> AppResult<String> {
    check_id(&session_id)?;
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || build_handoff(&st, &session_id))
        .await
        .map_err(|e| AppError::Process(e.to_string()))?
}

fn build_handoff(st: &AppState, session_id: &str) -> AppResult<String> {
    let (s, project, memory, events) = st.db.with(|c| {
        let s = repo::session_get(c, session_id)?;
        let project = match &s.project_id {
            Some(p) => Some(repo::project_get(c, p)?),
            None => None,
        };
        let memory = match &project {
            Some(p) => features::memory_list(c, &p.id)?,
            None => vec![],
        };
        let events = repo::event_list(c, Some(session_id), 200)?;
        Ok((s, project, memory, events))
    })?;
    let from = ProviderId::parse(&s.provider)
        .map(|p| providers::provider(p).info().display_name)
        .unwrap_or("agent");
    let mut md = String::new();
    md += "# Task handoff\n\n";
    md += &format!(
        "This task was started with {from} in DevCorePilot (session \"{}\"). Continue it from the current state of the repository.\n\n",
        s.name
    );
    md += "> Note: only the information below is transferred. The previous agent's internal conversation context is not available to you.\n\n";
    md += "## Objective\n\n_Describe the original objective here._\n\n";
    md += &format!("## Project\n\n- Path: `{}`\n", s.cwd);
    if let Some(p) = &project {
        md += &format!("- Project: {}\n", p.name);
        if !p.instructions.trim().is_empty() {
            md += &format!("\n### Project instructions\n\n{}\n", p.instructions.trim());
        }
    }
    let cwd = Path::new(&s.cwd);
    if git::is_repo(cwd) {
        if let Ok(gs) = git::status(cwd) {
            md += &format!(
                "\n## Git status\n\n- Branch: `{}`\n",
                gs.branch.as_deref().unwrap_or("(detached)")
            );
            if gs.files.is_empty() {
                md += "- Working tree clean\n";
            } else {
                md += "\nFiles changed (uncommitted):\n\n";
                for f in gs.files.iter().take(100) {
                    md += &format!("- `{}` ({})\n", f.path, f.kind);
                }
                if gs.files.len() > 100 {
                    md += &format!("- … and {} more\n", gs.files.len() - 100);
                }
            }
        }
        if let Ok(log) = git::log(cwd, 5)
            && !log.is_empty()
        {
            md += "\nRecent commits:\n\n";
            for c in log {
                md += &format!("- `{}` {}\n", c.short, c.subject);
            }
        }
    }
    let agent_messages: Vec<_> = events
        .iter()
        .filter(|e| {
            e.kind.starts_with("agent:") && e.detail.as_deref().is_some_and(|d| !d.is_empty())
        })
        .take(5)
        .collect();
    if let Some(last) = &s.last_message {
        md += &format!("\n## Last reported agent message\n\n{}\n", last.trim());
    }
    if agent_messages.len() > 1 {
        md += "\n## Recent agent events\n\n";
        for e in agent_messages.iter().rev() {
            md += &format!(
                "- {} — {}\n",
                e.kind.trim_start_matches("agent:"),
                repo::truncate(e.detail.as_deref().unwrap_or(""), 300).replace('\n', " ")
            );
        }
    }
    let decisions: Vec<_> = memory
        .iter()
        .filter(|m| m.kind == "decision" || m.kind == "convention")
        .collect();
    if !decisions.is_empty() {
        md += "\n## Decisions and conventions\n\n";
        for m in decisions {
            md += &format!(
                "- **{}**: {}\n",
                m.title,
                repo::truncate(m.body.trim(), 400).replace('\n', " ")
            );
        }
    }
    let issues: Vec<_> = memory.iter().filter(|m| m.kind == "issue").collect();
    md += "\n## Errors and blockers\n\n";
    if issues.is_empty() {
        md += "_None recorded._\n";
    } else {
        for m in issues {
            md += &format!(
                "- **{}**: {}\n",
                m.title,
                repo::truncate(m.body.trim(), 400).replace('\n', " ")
            );
        }
    }
    md += "\n## Remaining tasks\n\n- _List what is left to do._\n";
    Ok(md)
}

// ───────────── Usage & quotas (measured, Lot A.3) ─────────────

/// Consumption over the last `days` days from the providers' documented usage data.
#[tauri::command]
pub async fn usage_report(
    state: State<'_, Arc<AppState>>,
    days: i64,
) -> AppResult<crate::usage::UsageReport> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || st.db.with(|c| crate::usage::report(c, days)))
        .await
        .map_err(|e| AppError::Process(e.to_string()))?
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaView {
    #[serde(flatten)]
    snapshot: crate::usage::QuotaSnapshot,
    /// Ceiling (percent) above which queued prompts pause, if enabled.
    ceiling: Option<f64>,
    paused: bool,
}

/// Latest quota windows still in force (Claude status line `rate_limits`).
#[tauri::command]
pub async fn usage_quota(state: State<'_, Arc<AppState>>) -> AppResult<QuotaView> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let now = chrono::Utc::now().timestamp();
        let snapshot = st.db.with(|c| crate::usage::quota_current(c, now))?;
        Ok(QuotaView {
            ceiling: crate::usage::ceiling(&st.db),
            paused: crate::usage::paused_by_ceiling(&st.db, now).is_some(),
            snapshot,
        })
    })
    .await
    .map_err(|e| AppError::Process(e.to_string()))?
}
