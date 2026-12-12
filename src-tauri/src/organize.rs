//! Organization (Lot A.4): groups and sub-groups, pinning, colors, session templates, scheduled
//! prompts, global full-text search (sessions + memory), Markdown export, "open in editor".

use crate::db::repo::{self, SessionRecord};
use crate::error::{AppError, AppResult};
use crate::session::SessionManager;
use chrono::{DateTime, Datelike, Duration as CDuration, Local, Utc, Weekday};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

pub const COLORS: &[&str] = &[
    "red", "orange", "amber", "green", "teal", "blue", "violet", "pink",
];

fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn check_color(c: &Option<String>) -> AppResult<()> {
    match c {
        Some(c) if !COLORS.contains(&c.as_str()) => {
            Err(AppError::Validation("unknown color".into()))
        }
        _ => Ok(()),
    }
}

fn clean_name(s: &str, max: usize) -> AppResult<String> {
    let n: String = s.trim().chars().take(max).collect();
    if n.is_empty() {
        return Err(AppError::Validation("a name is required".into()));
    }
    Ok(n)
}

// ───────────── groups ─────────────

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub color: Option<String>,
    pub sort_order: i64,
}

pub fn group_list(c: &Connection) -> AppResult<Vec<Group>> {
    let mut st = c.prepare("SELECT id, name, parent_id, color, sort_order FROM session_groups ORDER BY sort_order, name")?;
    let v = st
        .query_map([], |r| {
            Ok(Group {
                id: r.get(0)?,
                name: r.get(1)?,
                parent_id: r.get(2)?,
                color: r.get(3)?,
                sort_order: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

fn group_get(c: &Connection, id: &str) -> AppResult<Group> {
    group_list(c)?
        .into_iter()
        .find(|g| g.id == id)
        .ok_or_else(|| AppError::NotFound("group not found".into()))
}

pub fn group_create(
    c: &Connection,
    name: &str,
    parent_id: Option<&str>,
    color: Option<String>,
) -> AppResult<Group> {
    check_color(&color)?;
    if let Some(p) = parent_id {
        group_get(c, p)?;
    }
    let id = uuid::Uuid::new_v4().to_string();
    c.execute(
        "INSERT INTO session_groups (id, name, parent_id, color, sort_order, created_at)
         VALUES (?1, ?2, ?3, ?4, (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM session_groups), ?5)",
        params![id, clean_name(name, 100)?, parent_id, color, now()],
    )?;
    group_get(c, &id)
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GroupPatch {
    pub name: Option<String>,
    /// `Some(None)` moves the group to the top level.
    #[serde(default, deserialize_with = "double_option")]
    pub parent_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub color: Option<Option<String>>,
}

/// Distinguish an absent field (`None`) from an explicit `null` (`Some(None)`) in patches.
fn double_option<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

pub fn group_update(c: &Connection, id: &str, p: GroupPatch) -> AppResult<Group> {
    let cur = group_get(c, id)?;
    let parent = p.parent_id.unwrap_or(cur.parent_id.clone());
    if let Some(pid) = &parent {
        // No cycles: the new parent may not be the group itself or one of its descendants.
        let groups = group_list(c)?;
        let mut at = Some(pid.clone());
        while let Some(g) = at {
            if g == id {
                return Err(AppError::Validation(
                    "a group cannot be moved inside itself".into(),
                ));
            }
            at = groups
                .iter()
                .find(|x| x.id == g)
                .and_then(|x| x.parent_id.clone());
        }
        group_get(c, pid)?;
    }
    let color = p.color.unwrap_or(cur.color.clone());
    check_color(&color)?;
    let name = match p.name {
        Some(n) => clean_name(&n, 100)?,
        None => cur.name,
    };
    c.execute(
        "UPDATE session_groups SET name = ?2, parent_id = ?3, color = ?4 WHERE id = ?1",
        params![id, name, parent, color],
    )?;
    group_get(c, id)
}

/// Deletes a group and its sub-groups; their sessions become ungrouped (never deleted).
pub fn group_delete(c: &Connection, id: &str) -> AppResult<()> {
    c.execute("DELETE FROM session_groups WHERE id = ?1", [id])?;
    Ok(())
}

// ───────────── per-session organization ─────────────

pub fn session_set_group(
    c: &Connection,
    id: &str,
    group_id: Option<&str>,
) -> AppResult<SessionRecord> {
    if let Some(g) = group_id {
        group_get(c, g)?;
    }
    c.execute(
        "UPDATE sessions SET group_id = ?2 WHERE id = ?1",
        params![id, group_id],
    )?;
    repo::session_get(c, id)
}

pub fn session_set_pinned(c: &Connection, id: &str, pinned: bool) -> AppResult<SessionRecord> {
    c.execute(
        "UPDATE sessions SET pinned = ?2 WHERE id = ?1",
        params![id, pinned as i64],
    )?;
    repo::session_get(c, id)
}

pub fn session_set_color(
    c: &Connection,
    id: &str,
    color: Option<String>,
) -> AppResult<SessionRecord> {
    check_color(&color)?;
    c.execute(
        "UPDATE sessions SET color = ?2 WHERE id = ?1",
        params![id, color],
    )?;
    repo::session_get(c, id)
}

// ───────────── templates ─────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionTemplate {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub provider: String,
    pub project_id: Option<String>,
    pub session_name: Option<String>,
    pub initial_prompt: Option<String>,
    pub group_id: Option<String>,
    /// Claude Code options of sessions made from this template.
    #[serde(default)]
    pub launch: Option<crate::providers::LaunchOptions>,
}

pub fn template_list(c: &Connection) -> AppResult<Vec<SessionTemplate>> {
    let mut st = c.prepare(
        "SELECT id, name, provider, project_id, session_name, initial_prompt, group_id, launch_options FROM session_templates ORDER BY name",
    )?;
    let v = st
        .query_map([], |r| {
            Ok(SessionTemplate {
                id: r.get(0)?,
                name: r.get(1)?,
                provider: r.get(2)?,
                project_id: r.get(3)?,
                session_name: r.get(4)?,
                initial_prompt: r.get(5)?,
                group_id: r.get(6)?,
                launch: r
                    .get::<_, Option<String>>(7)?
                    .and_then(|j| serde_json::from_str(&j).ok()),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

/// Create or replace (same name) a template.
pub fn template_save(c: &Connection, t: SessionTemplate) -> AppResult<SessionTemplate> {
    if crate::providers::ProviderId::parse(&t.provider).is_none() {
        return Err(AppError::Validation("unknown provider".into()));
    }
    if t.initial_prompt.as_ref().is_some_and(|p| p.len() > 20_000) {
        return Err(AppError::Validation(
            "the initial prompt is too long".into(),
        ));
    }
    let launch = t.launch.clone().unwrap_or_default().normalized();
    if let Some(p) = crate::providers::ProviderId::parse(&t.provider) {
        launch.validate(p).map_err(AppError::Validation)?;
    }
    let launch_json = (!launch.is_empty())
        .then(|| serde_json::to_string(&launch))
        .transpose()
        .map_err(|e| AppError::Validation(e.to_string()))?;
    let name = clean_name(&t.name, 100)?;
    let ts = now();
    let existing: Option<String> = c
        .query_row(
            "SELECT id FROM session_templates WHERE name = ?1",
            [&name],
            |r| r.get(0),
        )
        .optional()?;
    let id = existing.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    c.execute(
        "INSERT INTO session_templates (id, name, provider, project_id, session_name, initial_prompt, group_id, created_at, updated_at, launch_options)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9)
         ON CONFLICT(id) DO UPDATE SET provider = ?3, project_id = ?4, session_name = ?5, initial_prompt = ?6,
           group_id = ?7, updated_at = ?8, launch_options = ?9",
        params![id, name, t.provider, t.project_id, t.session_name, t.initial_prompt, t.group_id, ts, launch_json],
    )?;
    template_list(c)?
        .into_iter()
        .find(|x| x.id == id)
        .ok_or_else(|| AppError::NotFound("template".into()))
}

pub fn template_delete(c: &Connection, id: &str) -> AppResult<()> {
    c.execute("DELETE FROM session_templates WHERE id = ?1", [id])?;
    Ok(())
}

// ───────────── scheduled prompts ─────────────

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledPrompt {
    pub id: String,
    pub session_id: String,
    pub body: String,
    pub next_run_at: String,
    pub repeat: String,
    pub status: String,
    pub last_run_at: Option<String>,
    pub last_result: Option<String>,
}

const SCHED_COLS: &str =
    "id, session_id, body, next_run_at, repeat, status, last_run_at, last_result";

fn sched_row(r: &rusqlite::Row) -> rusqlite::Result<ScheduledPrompt> {
    Ok(ScheduledPrompt {
        id: r.get(0)?,
        session_id: r.get(1)?,
        body: r.get(2)?,
        next_run_at: r.get(3)?,
        repeat: r.get(4)?,
        status: r.get(5)?,
        last_run_at: r.get(6)?,
        last_result: r.get(7)?,
    })
}

pub fn schedule_create(
    c: &Connection,
    session_id: &str,
    body: &str,
    run_at: &str,
    repeat: &str,
    now: DateTime<Utc>,
) -> AppResult<ScheduledPrompt> {
    if !["once", "daily", "weekdays"].contains(&repeat) {
        return Err(AppError::Validation(
            "repeat must be once, daily or weekdays".into(),
        ));
    }
    if body.trim().is_empty() || body.len() > 20_000 {
        return Err(AppError::Validation(
            "the prompt must be non-empty and under 20,000 characters".into(),
        ));
    }
    let at = DateTime::parse_from_rfc3339(run_at)
        .map_err(|_| AppError::Validation("invalid date".into()))?
        .with_timezone(&Utc);
    if at < now - CDuration::minutes(1) || at > now + CDuration::days(366) {
        return Err(AppError::Validation(
            "choose a time in the next 12 months".into(),
        ));
    }
    repo::session_get(c, session_id)?;
    let id = uuid::Uuid::new_v4().to_string();
    c.execute(
        "INSERT INTO scheduled_prompts (id, session_id, body, next_run_at, repeat, status, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6)",
        params![id, session_id, body, at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true), repeat, now.to_rfc3339()],
    )?;
    Ok(c.query_row(
        &format!("SELECT {SCHED_COLS} FROM scheduled_prompts WHERE id = ?1"),
        [&id],
        sched_row,
    )?)
}

pub fn schedule_list(c: &Connection, session_id: Option<&str>) -> AppResult<Vec<ScheduledPrompt>> {
    let mut st = c.prepare(&format!(
        "SELECT {SCHED_COLS} FROM scheduled_prompts WHERE (?1 IS NULL OR session_id = ?1)
         ORDER BY status = 'pending' DESC, next_run_at"
    ))?;
    let v = st
        .query_map([session_id], sched_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

pub fn schedule_cancel(c: &Connection, id: &str) -> AppResult<()> {
    c.execute(
        "UPDATE scheduled_prompts SET status = 'cancelled' WHERE id = ?1 AND status = 'pending'",
        [id],
    )?;
    Ok(())
}

pub fn schedule_due(c: &Connection, now: DateTime<Utc>) -> AppResult<Vec<ScheduledPrompt>> {
    let mut st = c.prepare(&format!(
        "SELECT {SCHED_COLS} FROM scheduled_prompts WHERE status = 'pending' AND next_run_at <= ?1 ORDER BY next_run_at"
    ))?;
    let v = st
        .query_map(
            [now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)],
            sched_row,
        )?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

/// Next occurrence after `from` keeping the same local time of day.
pub fn next_occurrence(from: DateTime<Utc>, repeat: &str) -> Option<DateTime<Utc>> {
    let local = from.with_timezone(&Local);
    let mut next = local + CDuration::days(1);
    if repeat == "weekdays" {
        while matches!(next.weekday(), Weekday::Sat | Weekday::Sun) {
            next += CDuration::days(1);
        }
    } else if repeat != "daily" {
        return None;
    }
    Some(next.with_timezone(&Utc))
}

/// Record the outcome of a due prompt: one-off prompts end; repeating ones move to the next
/// occurrence (skipping occurrences already in the past).
pub fn schedule_record(
    c: &Connection,
    p: &ScheduledPrompt,
    sent: bool,
    result: &str,
    now: DateTime<Utc>,
) -> AppResult<()> {
    let ts = now.to_rfc3339();
    let due = DateTime::parse_from_rfc3339(&p.next_run_at)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or(now);
    match next_occurrence(due, &p.repeat) {
        Some(mut next) => {
            while next <= now {
                next = next_occurrence(next, &p.repeat).unwrap_or(now + CDuration::days(1));
            }
            c.execute(
                "UPDATE scheduled_prompts SET next_run_at = ?2, last_run_at = ?3, last_result = ?4 WHERE id = ?1",
                params![p.id, next.to_rfc3339_opts(chrono::SecondsFormat::Secs, true), ts, result],
            )?;
        }
        None => {
            c.execute(
                "UPDATE scheduled_prompts SET status = ?2, last_run_at = ?3, last_result = ?4 WHERE id = ?1",
                params![p.id, if sent { "sent" } else { "missed" }, ts, result],
            )?;
        }
    }
    Ok(())
}

/// Handle due scheduled prompts: each is **added to its session's prompt queue** and the user is
/// notified. Nothing is typed into the terminal unattended — a Claude Code agent can show its own
/// menus after a turn without any documented event, and a typed Enter would answer them.
/// Returns how many prompts were queued.
pub fn run_due(mgr: &SessionManager, db: &crate::db::Database, now: DateTime<Utc>) -> usize {
    let Ok(due) = db.with(|c| schedule_due(c, now)) else {
        return 0;
    };
    let mut queued = 0;
    for p in due {
        let ok = db
            .with(|c| {
                crate::features::queue_add_auto(c, &p.session_id, &p.body)?;
                repo::event_insert(
                    c,
                    &p.session_id,
                    "scheduled_prompt_queued",
                    Some(&repo::truncate(&p.body, 200)),
                )?;
                schedule_record(c, &p, true, "queued", now)
            })
            .is_ok();
        if ok {
            queued += 1;
            mgr.notify_user(
                &p.session_id,
                crate::i18n::scheduled_title(crate::i18n::lang(db)),
                &crate::i18n::scheduled_body(crate::i18n::lang(db), &repo::truncate(&p.body, 120)),
            );
        } else {
            let _ = db.with(|c| schedule_record(c, &p, false, "missed: could not queue", now));
        }
    }
    queued
}

// ───────────── search ─────────────

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    /// `session` | `memory`
    pub kind: &'static str,
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub session_id: Option<String>,
    pub provider: Option<String>,
    pub updated_at: Option<String>,
}

/// Full-text search (accent-insensitive, prefix) over sessions — names, folders, prompts and
/// agent replies recorded from documented events — and over the AI memory.
pub fn search(c: &Connection, query: &str, limit: i64) -> AppResult<Vec<SearchHit>> {
    let Some(q) = crate::memory::fts_query(query) else {
        return Ok(Vec::new());
    };
    let limit = limit.clamp(1, 100);
    let mut st = c.prepare(
        "SELECT f.session_id, s.name, s.provider, s.last_activity_at,
                snippet(session_fts, 2, '[', ']', '…', 12) AS snip, bm25(session_fts) AS rank
         FROM session_fts f JOIN sessions s ON s.id = f.session_id
         WHERE session_fts MATCH ?1 ORDER BY rank LIMIT 400",
    )?;
    let mut seen = std::collections::HashSet::new();
    let mut hits: Vec<SearchHit> = Vec::new();
    for row in st.query_map([&q], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, String>(4)?,
        ))
    })? {
        let (sid, name, provider, at, snip) = row?;
        if seen.insert(sid.clone()) {
            hits.push(SearchHit {
                kind: "session",
                id: sid.clone(),
                title: name,
                snippet: snip,
                session_id: Some(sid),
                provider: Some(provider),
                updated_at: at,
            });
        }
        if hits.len() as i64 >= limit {
            break;
        }
    }
    let mut st = c.prepare(
        "SELECT m.id, m.title, m.session_id, m.updated_at, snippet(ai_memories_fts, 2, '[', ']', '…', 12)
         FROM ai_memories_fts f JOIN ai_memories m ON m.id = f.memory_id
         WHERE ai_memories_fts MATCH ?1 ORDER BY bm25(ai_memories_fts) LIMIT ?2",
    )?;
    for row in st.query_map(params![q, limit], |r| {
        Ok(SearchHit {
            kind: "memory",
            id: r.get(0)?,
            title: r.get(1)?,
            session_id: r.get(2)?,
            updated_at: r.get(3)?,
            snippet: r.get(4)?,
            provider: None,
        })
    })? {
        hits.push(row?);
    }
    Ok(hits)
}

// ───────────── export ─────────────

/// Markdown export of a session, built from DevCorePilot's own activity log (prompts and agent
/// replies from documented hook events) — not from the provider's transcript.
pub fn session_markdown(c: &Connection, id: &str) -> AppResult<String> {
    let s = repo::session_get(c, id)?;
    let project = s
        .project_id
        .as_deref()
        .and_then(|p| repo::project_get(c, p).ok())
        .map(|p| p.name);
    let mut out = format!("# {}\n\n", s.name);
    out.push_str(&format!(
        "- Agent: {}\n- Project: {}\n- Folder: `{}`\n- Created: {}\n- Status: {} ({})\n",
        s.provider,
        project.as_deref().unwrap_or("—"),
        s.cwd,
        s.created_at,
        s.status,
        s.status_confidence
    ));
    if let Some(p) = &s.provider_session_id {
        out.push_str(&format!("- Provider session id: `{p}`\n"));
    }
    if let Some(m) = crate::memory::for_session(c, id)? {
        out.push_str(&format!(
            "\n## Summary\n\n**{}** — {}\n",
            m.title, m.summary
        ));
    }
    out.push_str("\n## Conversation\n\n> Built from DevCorePilot's activity log (documented agent events), not the provider transcript. Messages longer than 2,000 characters are truncated.\n");
    let mut st = c.prepare(
        "SELECT kind, detail, created_at FROM session_events WHERE session_id = ?1 ORDER BY id",
    )?;
    let rows = st.query_map([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (kind, detail, at) = row?;
        let time = &at[..16.min(at.len())];
        match (kind.as_str(), detail) {
            ("agent:UserPromptSubmit" | "queue_prompt_sent" | "scheduled_prompt_sent", Some(d)) => {
                out.push_str(&format!("\n### You · {time}\n\n{d}\n"))
            }
            ("agent:Stop" | "agent:agent-turn-complete", Some(d)) => {
                out.push_str(&format!("\n### Agent · {time}\n\n{d}\n"))
            }
            ("started" | "resumed" | "forked" | "exited" | "reattached", d) => {
                out.push_str(&format!(
                    "\n_{time} — {kind}{}_\n",
                    d.map(|d| format!(": {}", repo::truncate(&d, 120)))
                        .unwrap_or_default()
                ))
            }
            _ => {}
        }
    }
    Ok(out)
}

// ───────────── editors ─────────────

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Editor {
    pub id: &'static str,
    pub label: &'static str,
    pub path: String,
}

const EDITORS: &[(&str, &str, &str)] = &[
    ("vscode", "VS Code", "code"),
    ("cursor", "Cursor", "cursor"),
    ("windsurf", "Windsurf", "windsurf"),
    ("zed", "Zed", "zed"),
];

/// Editors whose command-line launcher is on the PATH.
pub fn detect_editors() -> Vec<Editor> {
    EDITORS
        .iter()
        .filter_map(|(id, label, exe)| {
            which::which(exe).ok().map(|p| Editor {
                id,
                label,
                path: p.to_string_lossy().into_owned(),
            })
        })
        .collect()
}

/// Open `dir` (an existing absolute folder) with the editor's own launcher; argv only, no shell.
pub fn open_in_editor(editor: &str, dir: &str) -> AppResult<()> {
    let p = std::path::Path::new(dir);
    if !p.is_absolute() || !p.is_dir() {
        return Err(AppError::Validation("the folder does not exist".into()));
    }
    let e = detect_editors()
        .into_iter()
        .find(|e| e.id == editor)
        .ok_or_else(|| AppError::Validation("this editor was not found on the PATH".into()))?;
    let mut cmd = std::process::Command::new(&e.path);
    cmd.arg(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| AppError::Process(format!("cannot open the editor: {e}")))
}

#[cfg(test)]
mod tests;
