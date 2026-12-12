//! Prompt library, prompt queue, project memory, usage analytics and cross-agent handoff.

use crate::db::{new_id, now};
use crate::error::{AppError, AppResult};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

// ───────────── Prompt library ─────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PromptTemplate {
    pub id: String,
    pub title: String,
    pub body: String,
    pub category: String,
    pub favorite: bool,
    pub project_id: Option<String>,
    pub tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptInput {
    pub id: Option<String>,
    pub title: String,
    pub body: String,
    pub category: Option<String>,
    pub favorite: Option<bool>,
    pub project_id: Option<String>,
    pub tags: Option<Vec<String>>,
}

fn tags_of(c: &Connection, id: &str) -> AppResult<Vec<String>> {
    let mut st =
        c.prepare("SELECT tag FROM prompt_template_tags WHERE template_id = ?1 ORDER BY tag")?;
    let v = st
        .query_map([id], |r| r.get(0))?
        .collect::<Result<Vec<String>, _>>()?;
    Ok(v)
}

fn prompt_row(r: &Row) -> rusqlite::Result<PromptTemplate> {
    Ok(PromptTemplate {
        id: r.get("id")?,
        title: r.get("title")?,
        body: r.get("body")?,
        category: r.get("category")?,
        favorite: r.get::<_, i64>("favorite")? != 0,
        project_id: r.get("project_id")?,
        tags: vec![],
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
    })
}

pub fn prompt_list(c: &Connection) -> AppResult<Vec<PromptTemplate>> {
    let mut st =
        c.prepare("SELECT * FROM prompt_templates ORDER BY favorite DESC, updated_at DESC")?;
    let mut v = st
        .query_map([], prompt_row)?
        .collect::<Result<Vec<_>, _>>()?;
    for p in &mut v {
        p.tags = tags_of(c, &p.id)?;
    }
    Ok(v)
}

pub fn prompt_save(c: &Connection, input: PromptInput) -> AppResult<PromptTemplate> {
    let title = input.title.trim();
    if title.is_empty() || title.len() > 200 {
        return Err(AppError::Validation(
            "title must be 1–200 characters".into(),
        ));
    }
    if input.body.trim().is_empty() || input.body.len() > 200_000 {
        return Err(AppError::Validation(
            "prompt body must be non-empty and under 200 KB".into(),
        ));
    }
    let category = input
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("General");
    let ts = now();
    let id = match input.id {
        Some(id) => {
            let n = c.execute(
                "UPDATE prompt_templates SET title=?2, body=?3, category=?4, favorite=?5, project_id=?6, updated_at=?7 WHERE id=?1",
                params![id, title, input.body, category, input.favorite.unwrap_or(false) as i64, input.project_id, ts],
            )?;
            if n == 0 {
                return Err(AppError::NotFound("prompt".into()));
            }
            id
        }
        None => {
            let id = new_id();
            c.execute(
                "INSERT INTO prompt_templates (id, title, body, category, favorite, project_id, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?7)",
                params![id, title, input.body, category, input.favorite.unwrap_or(false) as i64, input.project_id, ts],
            )?;
            id
        }
    };
    if let Some(tags) = input.tags {
        c.execute(
            "DELETE FROM prompt_template_tags WHERE template_id = ?1",
            [&id],
        )?;
        for t in tags
            .iter()
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty() && t.len() <= 40)
            .take(20)
        {
            c.execute(
                "INSERT OR IGNORE INTO prompt_template_tags (template_id, tag) VALUES (?1, ?2)",
                params![id, t],
            )?;
        }
    }
    let mut p = c.query_row(
        "SELECT * FROM prompt_templates WHERE id = ?1",
        [&id],
        prompt_row,
    )?;
    p.tags = tags_of(c, &id)?;
    Ok(p)
}

pub fn prompt_delete(c: &Connection, id: &str) -> AppResult<()> {
    c.execute("DELETE FROM prompt_templates WHERE id = ?1", [id])?;
    Ok(())
}

// ───────────── Prompt queue ─────────────

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub id: String,
    pub session_id: String,
    pub body: String,
    pub position: i64,
    pub status: String,
    pub created_at: String,
    pub sent_at: Option<String>,
    /// Delivered at the end of a turn through the documented Claude Stop hook (TD-023).
    pub auto_deliver: bool,
}

fn queue_row(r: &Row) -> rusqlite::Result<QueueItem> {
    Ok(QueueItem {
        id: r.get("id")?,
        session_id: r.get("session_id")?,
        body: r.get("body")?,
        position: r.get("position")?,
        status: r.get("status")?,
        created_at: r.get("created_at")?,
        sent_at: r.get("sent_at")?,
        auto_deliver: r.get::<_, i64>("auto_deliver")? != 0,
    })
}

pub fn queue_list(c: &Connection, session_id: &str) -> AppResult<Vec<QueueItem>> {
    let mut st = c.prepare(
        "SELECT * FROM prompt_queue_items WHERE session_id = ?1 AND status <> 'cancelled'
         ORDER BY CASE status WHEN 'pending' THEN 0 ELSE 1 END, position, created_at",
    )?;
    let v = st
        .query_map([session_id], queue_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

pub fn queue_add(c: &Connection, session_id: &str, body: &str) -> AppResult<QueueItem> {
    if body.trim().is_empty() || body.len() > 200_000 {
        return Err(AppError::Validation(
            "prompt must be non-empty and under 200 KB".into(),
        ));
    }
    let pos: i64 = c.query_row(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM prompt_queue_items WHERE session_id = ?1",
        [session_id],
        |r| r.get(0),
    )?;
    let id = new_id();
    c.execute(
        "INSERT INTO prompt_queue_items (id, session_id, body, position, created_at) VALUES (?1,?2,?3,?4,?5)",
        params![id, session_id, body, pos, now()],
    )?;
    Ok(c.query_row(
        "SELECT * FROM prompt_queue_items WHERE id = ?1",
        [&id],
        queue_row,
    )?)
}

pub fn queue_update(c: &Connection, id: &str, body: &str) -> AppResult<()> {
    if body.trim().is_empty() {
        return Err(AppError::Validation("prompt must be non-empty".into()));
    }
    let n = c.execute(
        "UPDATE prompt_queue_items SET body = ?2 WHERE id = ?1 AND status = 'pending'",
        params![id, body],
    )?;
    if n == 0 {
        return Err(AppError::Conflict(
            "only pending prompts can be edited".into(),
        ));
    }
    Ok(())
}

pub fn queue_remove(c: &Connection, id: &str) -> AppResult<()> {
    c.execute(
        "DELETE FROM prompt_queue_items WHERE id = ?1 AND status = 'pending'",
        [id],
    )?;
    Ok(())
}

pub fn queue_reorder(c: &Connection, session_id: &str, ordered: &[String]) -> AppResult<()> {
    for (i, id) in ordered.iter().enumerate() {
        c.execute(
            "UPDATE prompt_queue_items SET position = ?3 WHERE id = ?1 AND session_id = ?2",
            params![id, session_id, i as i64],
        )?;
    }
    Ok(())
}

/// Add a prompt flagged for delivery at the end of the agent's turn (TD-023).
pub fn queue_add_auto(c: &Connection, session_id: &str, body: &str) -> AppResult<QueueItem> {
    let item = queue_add(c, session_id, body)?;
    c.execute(
        "UPDATE prompt_queue_items SET auto_deliver = 1 WHERE id = ?1",
        [&item.id],
    )?;
    Ok(QueueItem {
        auto_deliver: true,
        ..item
    })
}

/// Next pending prompt that may be delivered at turn end: every pending prompt when the
/// session's turn-end delivery is on (`all`), otherwise only prompts flagged `auto_deliver`.
pub fn queue_next_for_turn_end(
    c: &Connection,
    session_id: &str,
    all: bool,
) -> AppResult<Option<QueueItem>> {
    Ok(c.query_row(
        "SELECT * FROM prompt_queue_items WHERE session_id = ?1 AND status = 'pending'
         AND (?2 = 1 OR auto_deliver = 1) ORDER BY position, created_at LIMIT 1",
        params![session_id, all as i64],
        queue_row,
    )
    .optional()?)
}

/// Back to the queue: a prompt marked sent at a turn end that did not reach the agent.
pub fn queue_requeue(c: &Connection, id: &str) -> AppResult<()> {
    c.execute(
        "UPDATE prompt_queue_items SET status = 'pending', sent_at = NULL WHERE id = ?1 AND status = 'sent'",
        [id],
    )?;
    Ok(())
}
pub fn queue_next(c: &Connection, session_id: &str) -> AppResult<Option<QueueItem>> {
    Ok(c.query_row(
        "SELECT * FROM prompt_queue_items WHERE session_id = ?1 AND status = 'pending' ORDER BY position, created_at LIMIT 1",
        [session_id],
        queue_row,
    )
    .optional()?)
}

/// Claims a pending prompt for sending: `false` if it was no longer pending (already taken by a
/// turn end or a "Send next" running at the same time), so it is sent once.
pub fn queue_mark_sent(c: &Connection, id: &str) -> AppResult<bool> {
    Ok(c.execute(
        "UPDATE prompt_queue_items SET status = 'sent', sent_at = ?2 WHERE id = ?1 AND status = 'pending'",
        params![id, now()],
    )? == 1)
}

// ───────────── Project memory ─────────────

pub const MEMORY_KINDS: &[&str] = &[
    "architecture",
    "convention",
    "decision",
    "dependency",
    "issue",
    "instruction",
];

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MemoryEntry {
    pub id: String,
    pub project_id: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryInput {
    pub id: Option<String>,
    pub project_id: String,
    pub kind: String,
    pub title: String,
    pub body: String,
}

fn memory_row(r: &Row) -> rusqlite::Result<MemoryEntry> {
    Ok(MemoryEntry {
        id: r.get("id")?,
        project_id: r.get("project_id")?,
        kind: r.get("kind")?,
        title: r.get("title")?,
        body: r.get("body")?,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
    })
}

pub fn memory_list(c: &Connection, project_id: &str) -> AppResult<Vec<MemoryEntry>> {
    let mut st = c.prepare(
        "SELECT * FROM project_memory WHERE project_id = ?1 ORDER BY kind, updated_at DESC",
    )?;
    let v = st
        .query_map([project_id], memory_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

pub fn memory_save(c: &Connection, m: MemoryInput) -> AppResult<MemoryEntry> {
    if !MEMORY_KINDS.contains(&m.kind.as_str()) {
        return Err(AppError::Validation("invalid memory kind".into()));
    }
    let title = m.title.trim();
    if title.is_empty() || title.len() > 200 || m.body.len() > 100_000 {
        return Err(AppError::Validation(
            "title must be 1–200 characters and body under 100 KB".into(),
        ));
    }
    let ts = now();
    let id = match m.id {
        Some(id) => {
            let n = c.execute(
                "UPDATE project_memory SET kind=?2, title=?3, body=?4, updated_at=?5 WHERE id=?1 AND project_id=?6",
                params![id, m.kind, title, m.body, ts, m.project_id],
            )?;
            if n == 0 {
                return Err(AppError::NotFound("memory entry".into()));
            }
            id
        }
        None => {
            let id = new_id();
            c.execute(
                "INSERT INTO project_memory (id, project_id, kind, title, body, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?6)",
                params![id, m.project_id, m.kind, title, m.body, ts],
            )?;
            id
        }
    };
    Ok(c.query_row(
        "SELECT * FROM project_memory WHERE id = ?1",
        [&id],
        memory_row,
    )?)
}

pub fn memory_delete(c: &Connection, id: &str) -> AppResult<()> {
    c.execute("DELETE FROM project_memory WHERE id = ?1", [id])?;
    Ok(())
}

pub fn memory_markdown(project_name: &str, entries: &[MemoryEntry]) -> String {
    let mut out = format!("# Project memory — {project_name}\n");
    for kind in MEMORY_KINDS {
        let items: Vec<_> = entries.iter().filter(|e| e.kind == *kind).collect();
        if items.is_empty() {
            continue;
        }
        let mut heading = kind.to_string();
        heading[..1].make_ascii_uppercase();
        out += &format!("\n## {heading}\n");
        for e in items {
            out += &format!("\n### {}\n\n{}\n", e.title, e.body.trim());
        }
    }
    out
}

// ───────────── Usage analytics (measured from session records only) ─────────────

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProviderUsage {
    pub provider: String,
    pub sessions: i64,
    pub duration_secs: f64,
    pub failed: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayUsage {
    pub day: String,
    pub provider: String,
    pub sessions: i64,
    pub duration_secs: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectUsage {
    pub project_id: Option<String>,
    pub project_name: Option<String>,
    pub sessions: i64,
    pub duration_secs: f64,
}

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub total_sessions: i64,
    pub running_sessions: i64,
    pub total_duration_secs: f64,
    pub by_provider: Vec<ProviderUsage>,
    pub by_day: Vec<DayUsage>,
    pub by_project: Vec<ProjectUsage>,
}

/// Duration of a run = ended_at (or now) − started_at. Only sessions that actually started count.
const DURATION: &str = "MAX(0, (julianday(COALESCE(s.ended_at, strftime('%Y-%m-%dT%H:%M:%fZ','now'))) - julianday(s.started_at)) * 86400.0)";

pub fn usage_summary(c: &Connection, days: i64, running: i64) -> AppResult<UsageSummary> {
    let days = days.clamp(1, 3650);
    let since = format!("-{days} days");
    let mut sum = UsageSummary {
        running_sessions: running,
        ..Default::default()
    };
    let mut st = c.prepare(&format!(
        "SELECT s.provider, COUNT(*), COALESCE(SUM({DURATION}),0), SUM(s.status = 'failed')
         FROM sessions s WHERE s.started_at IS NOT NULL AND s.created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now', ?1)
         GROUP BY s.provider ORDER BY 2 DESC"
    ))?;
    sum.by_provider = st
        .query_map([&since], |r| {
            Ok(ProviderUsage {
                provider: r.get(0)?,
                sessions: r.get(1)?,
                duration_secs: r.get(2)?,
                failed: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    sum.total_sessions = sum.by_provider.iter().map(|p| p.sessions).sum();
    sum.total_duration_secs = sum.by_provider.iter().map(|p| p.duration_secs).sum();
    let mut st = c.prepare(&format!(
        "SELECT substr(s.created_at, 1, 10) AS day, s.provider, COUNT(*), COALESCE(SUM({DURATION}),0)
         FROM sessions s WHERE s.started_at IS NOT NULL AND s.created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now', ?1)
         GROUP BY day, s.provider ORDER BY day"
    ))?;
    sum.by_day = st
        .query_map([&since], |r| {
            Ok(DayUsage {
                day: r.get(0)?,
                provider: r.get(1)?,
                sessions: r.get(2)?,
                duration_secs: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut st = c.prepare(&format!(
        "SELECT s.project_id, p.name, COUNT(*), COALESCE(SUM({DURATION}),0)
         FROM sessions s LEFT JOIN projects p ON p.id = s.project_id
         WHERE s.started_at IS NOT NULL AND s.created_at >= strftime('%Y-%m-%dT%H:%M:%fZ','now', ?1)
         GROUP BY s.project_id ORDER BY 4 DESC LIMIT 20"
    ))?;
    sum.by_project = st
        .query_map([&since], |r| {
            Ok(ProjectUsage {
                project_id: r.get(0)?,
                project_name: r.get(1)?,
                sessions: r.get(2)?,
                duration_secs: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(sum)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Database, repo};

    #[test]
    fn prompts_with_tags() {
        let db = Database::open_in_memory().unwrap();
        db.with(|c| {
            let p = prompt_save(
                c,
                PromptInput {
                    id: None,
                    title: "Review".into(),
                    body: "Review {{file}}".into(),
                    category: None,
                    favorite: Some(true),
                    project_id: None,
                    tags: Some(vec!["Review".into(), " qa ".into(), "".into()]),
                },
            )?;
            assert_eq!(p.tags, vec!["qa", "review"]);
            assert_eq!(p.category, "General");
            let p2 = prompt_save(
                c,
                PromptInput {
                    id: Some(p.id.clone()),
                    title: "Review 2".into(),
                    body: "x".into(),
                    category: Some("QA".into()),
                    favorite: None,
                    project_id: None,
                    tags: None,
                },
            )?;
            assert_eq!(
                p2.tags,
                vec!["qa", "review"],
                "tags untouched when not provided"
            );
            assert_eq!(prompt_list(c)?.len(), 1);
            prompt_delete(c, &p.id)?;
            assert!(prompt_list(c)?.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn queue_order_and_states() {
        let db = Database::open_in_memory().unwrap();
        db.with(|c| {
            repo::session_insert(
                c,
                &repo::NewSession {
                    id: "s",
                    project_id: None,
                    provider: "codex",
                    name: "n",
                    cwd: "/",
                    provider_session_id: None,
                    worktree_path: None,
                },
            )?;
            let a = queue_add(c, "s", "first")?;
            let b = queue_add(c, "s", "second")?;
            queue_reorder(c, "s", &[b.id.clone(), a.id.clone()])?;
            assert_eq!(queue_next(c, "s")?.unwrap().body, "second");
            assert!(queue_mark_sent(c, &b.id)?);
            assert!(!queue_mark_sent(c, &b.id)?, "claimed once");
            assert!(
                queue_update(c, &b.id, "edit").is_err(),
                "sent prompts are immutable"
            );
            assert_eq!(queue_next(c, "s")?.unwrap().id, a.id);
            assert_eq!(queue_list(c, "s")?.len(), 2);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn memory_crud_and_export() {
        let db = Database::open_in_memory().unwrap();
        db.with(|c| {
            let p = repo::project_insert(c, "P", "/p")?;
            assert!(
                memory_save(
                    c,
                    MemoryInput {
                        id: None,
                        project_id: p.id.clone(),
                        kind: "bogus".into(),
                        title: "t".into(),
                        body: "b".into()
                    }
                )
                .is_err()
            );
            memory_save(
                c,
                MemoryInput {
                    id: None,
                    project_id: p.id.clone(),
                    kind: "decision".into(),
                    title: "Use SQLite".into(),
                    body: "Local-first.".into(),
                },
            )?;
            let md = memory_markdown("P", &memory_list(c, &p.id)?);
            assert!(md.contains("## Decision") && md.contains("### Use SQLite"));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn usage_counts_only_started_sessions() {
        let db = Database::open_in_memory().unwrap();
        db.with(|c| {
            for (id, started) in [("a", true), ("b", true), ("c", false)] {
                repo::session_insert(
                    c,
                    &repo::NewSession {
                        id,
                        project_id: None,
                        provider: "claude-code",
                        name: "n",
                        cwd: "/",
                        provider_session_id: None,
                        worktree_path: None,
                    },
                )?;
                if started {
                    repo::session_mark_started(c, id, Some(1))?;
                    repo::session_mark_ended(c, id, Some(0), "stopped")?;
                }
            }
            let u = usage_summary(c, 30, 0)?;
            assert_eq!(u.total_sessions, 2);
            assert_eq!(u.by_provider[0].provider, "claude-code");
            assert_eq!(u.by_day.len(), 1);
            Ok(())
        })
        .unwrap();
    }
}
