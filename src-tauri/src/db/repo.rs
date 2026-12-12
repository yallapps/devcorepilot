//! Repositories: typed access to tables. All SQL lives here.

use super::{new_id, now};
use crate::error::{AppError, AppResult};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

// ───────────────────────────── Projects ─────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    pub instructions: String,
    pub color: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub last_opened_at: Option<String>,
}

fn project_from_row(r: &Row) -> rusqlite::Result<Project> {
    Ok(Project {
        id: r.get("id")?,
        name: r.get("name")?,
        path: r.get("path")?,
        instructions: r.get("instructions")?,
        color: r.get("color")?,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        last_opened_at: r.get("last_opened_at")?,
    })
}

pub fn project_insert(c: &Connection, name: &str, path: &str) -> AppResult<Project> {
    let exists: Option<String> = c
        .query_row("SELECT id FROM projects WHERE path = ?1", [path], |r| {
            r.get(0)
        })
        .optional()?;
    if exists.is_some() {
        return Err(AppError::Conflict(
            "this folder is already registered as a project".into(),
        ));
    }
    let id = new_id();
    let ts = now();
    c.execute(
        "INSERT INTO projects (id, name, path, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
        params![id, name, path, ts],
    )?;
    project_get(c, &id)
}

pub fn project_get(c: &Connection, id: &str) -> AppResult<Project> {
    c.query_row(
        "SELECT * FROM projects WHERE id = ?1",
        [id],
        project_from_row,
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound(format!("project {id}")))
}

pub fn project_list(c: &Connection) -> AppResult<Vec<Project>> {
    let mut st = c.prepare(
        "SELECT * FROM projects ORDER BY COALESCE(last_opened_at, created_at) DESC, name COLLATE NOCASE",
    )?;
    let rows = st
        .query_map([], project_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn project_update(
    c: &Connection,
    id: &str,
    name: Option<&str>,
    instructions: Option<&str>,
    color: Option<Option<&str>>,
) -> AppResult<Project> {
    let p = project_get(c, id)?;
    let color_v = match color {
        Some(v) => v.map(str::to_string),
        None => p.color.clone(),
    };
    c.execute(
        "UPDATE projects SET name = ?2, instructions = ?3, color = ?4, updated_at = ?5 WHERE id = ?1",
        params![id, name.unwrap_or(&p.name), instructions.unwrap_or(&p.instructions), color_v, now()],
    )?;
    project_get(c, id)
}

pub fn project_touch(c: &Connection, id: &str) -> AppResult<()> {
    c.execute(
        "UPDATE projects SET last_opened_at = ?2 WHERE id = ?1",
        params![id, now()],
    )?;
    Ok(())
}

/// Removes the project record only. Never touches files on disk.
pub fn project_delete(c: &Connection, id: &str) -> AppResult<()> {
    let n = c.execute("DELETE FROM projects WHERE id = ?1", [id])?;
    if n == 0 {
        return Err(AppError::NotFound(format!("project {id}")));
    }
    Ok(())
}

// ───────────────────────────── Sessions ─────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecord {
    pub id: String,
    pub project_id: Option<String>,
    pub provider: String,
    pub name: String,
    pub cwd: String,
    pub provider_session_id: Option<String>,
    pub status: String,
    pub status_confidence: String,
    pub pid: Option<i64>,
    pub exit_code: Option<i64>,
    pub last_message: Option<String>,
    pub worktree_path: Option<String>,
    pub archived: bool,
    pub created_at: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub last_activity_at: Option<String>,
    pub group_id: Option<String>,
    pub pinned: bool,
    pub color: Option<String>,
    /// Shell id of a terminal session (provider `shell`).
    pub shell: Option<String>,
    /// Claude Code options chosen for this session, reused on resume.
    pub launch_options: Option<crate::providers::LaunchOptions>,
}

fn session_from_row(r: &Row) -> rusqlite::Result<SessionRecord> {
    Ok(SessionRecord {
        id: r.get("id")?,
        project_id: r.get("project_id")?,
        provider: r.get("provider")?,
        name: r.get("name")?,
        cwd: r.get("cwd")?,
        provider_session_id: r.get("provider_session_id")?,
        status: r.get("status")?,
        status_confidence: r.get("status_confidence")?,
        pid: r.get("pid")?,
        exit_code: r.get("exit_code")?,
        last_message: r.get("last_message")?,
        worktree_path: r.get("worktree_path")?,
        archived: r.get::<_, i64>("archived")? != 0,
        created_at: r.get("created_at")?,
        started_at: r.get("started_at")?,
        ended_at: r.get("ended_at")?,
        last_activity_at: r.get("last_activity_at")?,
        group_id: r.get("group_id")?,
        pinned: r.get::<_, i64>("pinned")? != 0,
        color: r.get("color")?,
        shell: r.get("shell")?,
        launch_options: r
            .get::<_, Option<String>>("launch_options")?
            .and_then(|j| serde_json::from_str(&j).ok()),
    })
}

pub struct NewSession<'a> {
    pub id: &'a str,
    pub project_id: Option<&'a str>,
    pub provider: &'a str,
    pub name: &'a str,
    pub cwd: &'a str,
    pub provider_session_id: Option<&'a str>,
    pub worktree_path: Option<&'a str>,
}

pub fn session_insert(c: &Connection, s: &NewSession) -> AppResult<SessionRecord> {
    let ts = now();
    c.execute(
        "INSERT INTO sessions (id, project_id, provider, name, cwd, provider_session_id, worktree_path, status, status_confidence, created_at, last_activity_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'starting', 'measured', ?8, ?8)",
        params![s.id, s.project_id, s.provider, s.name, s.cwd, s.provider_session_id, s.worktree_path, ts],
    )?;
    session_get(c, s.id)
}

pub fn session_set_shell(c: &Connection, id: &str, shell: &str) -> AppResult<SessionRecord> {
    c.execute(
        "UPDATE sessions SET shell = ?2 WHERE id = ?1",
        params![id, shell],
    )?;
    session_get(c, id)
}

pub fn session_set_launch_options(
    c: &Connection,
    id: &str,
    o: &crate::providers::LaunchOptions,
) -> AppResult<SessionRecord> {
    let json = (!o.is_empty())
        .then(|| serde_json::to_string(o))
        .transpose()
        .map_err(|e| crate::error::AppError::Validation(e.to_string()))?;
    c.execute(
        "UPDATE sessions SET launch_options = ?2 WHERE id = ?1",
        params![id, json],
    )?;
    session_get(c, id)
}

pub fn session_get(c: &Connection, id: &str) -> AppResult<SessionRecord> {
    c.query_row(
        "SELECT * FROM sessions WHERE id = ?1",
        [id],
        session_from_row,
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound(format!("session {id}")))
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionFilter {
    pub project_id: Option<String>,
    pub provider: Option<String>,
    pub statuses: Option<Vec<String>>,
    pub query: Option<String>,
    pub include_archived: Option<bool>,
    pub limit: Option<i64>,
}

pub fn session_list(c: &Connection, f: &SessionFilter) -> AppResult<Vec<SessionRecord>> {
    let mut sql = String::from(
        "SELECT s.* FROM sessions s LEFT JOIN projects p ON p.id = s.project_id WHERE 1=1",
    );
    let mut args: Vec<Box<dyn rusqlite::ToSql>> = vec![];
    if let Some(pid) = &f.project_id {
        args.push(Box::new(pid.clone()));
        sql += &format!(" AND s.project_id = ?{}", args.len());
    }
    if let Some(pr) = &f.provider {
        args.push(Box::new(pr.clone()));
        sql += &format!(" AND s.provider = ?{}", args.len());
    }
    if let Some(sts) = &f.statuses
        && !sts.is_empty()
    {
        let mut ph = vec![];
        for s in sts {
            args.push(Box::new(s.clone()));
            ph.push(format!("?{}", args.len()));
        }
        sql += &format!(" AND s.status IN ({})", ph.join(","));
    }
    if let Some(q) = f.query.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        let like = format!(
            "%{}%",
            q.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        args.push(Box::new(like));
        let n = args.len();
        sql += &format!(
            " AND (s.name LIKE ?{n} ESCAPE '\\' OR s.cwd LIKE ?{n} ESCAPE '\\' OR COALESCE(s.last_message,'') LIKE ?{n} ESCAPE '\\' OR COALESCE(p.name,'') LIKE ?{n} ESCAPE '\\' OR COALESCE(s.provider_session_id,'') LIKE ?{n} ESCAPE '\\')"
        );
    }
    if !f.include_archived.unwrap_or(false) {
        sql += " AND s.archived = 0";
    }
    sql += " ORDER BY COALESCE(s.last_activity_at, s.created_at) DESC";
    args.push(Box::new(f.limit.unwrap_or(500).clamp(1, 5000)));
    sql += &format!(" LIMIT ?{}", args.len());
    let mut st = c.prepare(&sql)?;
    let refs: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| b.as_ref()).collect();
    let rows = st
        .query_map(refs.as_slice(), session_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn session_set_status(
    c: &Connection,
    id: &str,
    status: &str,
    confidence: &str,
    last_message: Option<&str>,
) -> AppResult<()> {
    c.execute(
        "UPDATE sessions SET status = ?2, status_confidence = ?3, last_message = COALESCE(?4, last_message), last_activity_at = ?5 WHERE id = ?1",
        params![id, status, confidence, last_message, now()],
    )?;
    Ok(())
}

pub fn session_mark_started(c: &Connection, id: &str, pid: Option<u32>) -> AppResult<()> {
    c.execute(
        "UPDATE sessions SET pid = ?2, started_at = ?3, ended_at = NULL, exit_code = NULL, last_activity_at = ?3 WHERE id = ?1",
        params![id, pid.map(i64::from), now()],
    )?;
    Ok(())
}

pub fn session_mark_ended(
    c: &Connection,
    id: &str,
    exit_code: Option<i64>,
    status: &str,
) -> AppResult<()> {
    let ts = now();
    c.execute(
        "UPDATE sessions SET status = ?2, status_confidence = 'measured', exit_code = ?3, pid = NULL, ended_at = ?4, last_activity_at = ?4 WHERE id = ?1",
        params![id, status, exit_code, ts],
    )?;
    Ok(())
}

pub fn session_set_provider_id(
    c: &Connection,
    id: &str,
    provider_session_id: &str,
) -> AppResult<()> {
    c.execute(
        "UPDATE sessions SET provider_session_id = ?2 WHERE id = ?1 AND (provider_session_id IS NULL OR provider_session_id <> ?2)",
        params![id, provider_session_id],
    )?;
    Ok(())
}

pub fn session_rename(c: &Connection, id: &str, name: &str) -> AppResult<()> {
    let n = c.execute(
        "UPDATE sessions SET name = ?2 WHERE id = ?1",
        params![id, name],
    )?;
    if n == 0 {
        return Err(AppError::NotFound(format!("session {id}")));
    }
    Ok(())
}

pub fn session_set_archived(c: &Connection, id: &str, archived: bool) -> AppResult<()> {
    c.execute(
        "UPDATE sessions SET archived = ?2 WHERE id = ?1",
        params![id, archived as i64],
    )?;
    Ok(())
}

pub fn session_delete(c: &Connection, id: &str) -> AppResult<()> {
    c.execute("DELETE FROM sessions WHERE id = ?1", [id])?;
    Ok(())
}

/// Sessions that the database believes are alive (used for crash reconciliation).
pub fn sessions_marked_live(c: &Connection) -> AppResult<Vec<SessionRecord>> {
    let mut st = c.prepare(
        "SELECT * FROM sessions WHERE status IN ('starting','working','waiting_for_input','ready','unknown') AND ended_at IS NULL",
    )?;
    let rows = st
        .query_map([], session_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

// ───────────────────────────── Events ─────────────────────────────

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionEvent {
    pub id: i64,
    pub session_id: String,
    pub kind: String,
    pub detail: Option<String>,
    pub created_at: String,
}

pub fn event_insert(
    c: &Connection,
    session_id: &str,
    kind: &str,
    detail: Option<&str>,
) -> AppResult<()> {
    let detail = detail.map(|d| truncate(d, 2000));
    c.execute(
        "INSERT INTO session_events (session_id, kind, detail, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![session_id, kind, detail, now()],
    )?;
    Ok(())
}

pub fn event_list(
    c: &Connection,
    session_id: Option<&str>,
    limit: i64,
) -> AppResult<Vec<SessionEvent>> {
    let mut st = c.prepare(
        "SELECT id, session_id, kind, detail, created_at FROM session_events
         WHERE (?1 IS NULL OR session_id = ?1) ORDER BY id DESC LIMIT ?2",
    )?;
    let rows = st
        .query_map(params![session_id, limit.clamp(1, 2000)], |r| {
            Ok(SessionEvent {
                id: r.get(0)?,
                session_id: r.get(1)?,
                kind: r.get(2)?,
                detail: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

// ───────────────────────────── Settings ─────────────────────────────

pub fn settings_all(c: &Connection) -> AppResult<serde_json::Map<String, serde_json::Value>> {
    let mut st = c.prepare("SELECT key, value FROM settings")?;
    let mut map = serde_json::Map::new();
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (k, v) = row?;
        if let Ok(val) = serde_json::from_str(&v) {
            map.insert(k, val);
        }
    }
    Ok(map)
}

pub fn setting_get(c: &Connection, key: &str) -> AppResult<Option<serde_json::Value>> {
    let v: Option<String> = c
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(v.and_then(|s| serde_json::from_str(&s).ok()))
}

pub fn setting_set(c: &Connection, key: &str, value: &serde_json::Value) -> AppResult<()> {
    c.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        params![key, serde_json::to_string(value)?, now()],
    )?;
    Ok(())
}

// ───────────────────────────── Provider configs ─────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub provider: String,
    pub custom_path: Option<String>,
    pub extra_args: Vec<String>,
    pub enabled: bool,
}

pub fn provider_config_get(c: &Connection, provider: &str) -> AppResult<ProviderConfig> {
    let row = c
        .query_row(
            "SELECT custom_path, extra_args, enabled FROM provider_configs WHERE provider = ?1",
            [provider],
            |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()?;
    Ok(match row {
        Some((custom_path, args, enabled)) => ProviderConfig {
            provider: provider.into(),
            custom_path,
            extra_args: serde_json::from_str(&args).unwrap_or_default(),
            enabled: enabled != 0,
        },
        None => ProviderConfig {
            provider: provider.into(),
            enabled: true,
            ..Default::default()
        },
    })
}

pub fn provider_config_set(c: &Connection, cfg: &ProviderConfig) -> AppResult<()> {
    c.execute(
        "INSERT INTO provider_configs (provider, custom_path, extra_args, enabled, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(provider) DO UPDATE SET custom_path = excluded.custom_path, extra_args = excluded.extra_args, enabled = excluded.enabled, updated_at = excluded.updated_at",
        params![cfg.provider, cfg.custom_path, serde_json::to_string(&cfg.extra_args)?, cfg.enabled as i64, now()],
    )?;
    Ok(())
}

/// Record the PID of a just-started process, unless it already ended meanwhile.
/// A session the host still runs, found again: live again with the host's PID, its start time
/// kept (it identifies the process, see `process::is_session_process`).
pub fn session_reattach(c: &Connection, id: &str, pid: Option<u32>) -> AppResult<()> {
    c.execute(
        "UPDATE sessions SET pid = ?2, ended_at = NULL, exit_code = NULL,
         started_at = COALESCE(started_at, ?3), last_activity_at = ?3 WHERE id = ?1",
        params![id, pid.map(i64::from), now()],
    )?;
    Ok(())
}

pub fn session_set_pid(c: &Connection, id: &str, pid: Option<u32>) -> AppResult<()> {
    c.execute(
        "UPDATE sessions SET pid = ?2 WHERE id = ?1 AND ended_at IS NULL",
        params![id, pid.map(i64::from)],
    )?;
    Ok(())
}

/// Forgets the recorded worktree at `path` of a project, however the path is spelled (`\` or
/// `/`, letter case on Windows): git and the interface print it differently from how it was saved.
/// Spelling only: this runs under the database lock, where the disk (perhaps an offline network
/// drive) must not be touched.
pub fn worktree_forget(c: &Connection, project_id: &str, path: &str) -> AppResult<()> {
    let ids: Vec<String> = {
        let mut q = c.prepare("SELECT id, path FROM git_worktrees WHERE project_id = ?1")?;
        q.query_map([project_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .filter_map(Result::ok)
        .filter(|(_, p)| crate::git::same_spelling(p, path))
        .map(|(id, _)| id)
        .collect()
    };
    for id in ids {
        c.execute("DELETE FROM git_worktrees WHERE id = ?1", [&id])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    #[test]
    fn reattaching_keeps_the_start_time() {
        let db = Database::open_in_memory().unwrap();
        db.with(|c| {
            c.execute(
                "INSERT INTO sessions (id, provider, cwd, name, status, status_confidence, created_at, started_at, ended_at, pid)
                 VALUES ('s1', 'codex', '/x', 'n', 'stopped', 'measured', '2026-01-01T00:00:00.000Z',
                         '2026-01-01T00:00:00.000Z', '2026-01-01T01:00:00.000Z', 1)",
                [],
            )?;
            session_reattach(c, "s1", Some(42))?;
            let r = session_get(c, "s1")?;
            assert_eq!(r.started_at.as_deref(), Some("2026-01-01T00:00:00.000Z"));
            assert_eq!((r.pid, r.ended_at), (Some(42), None));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_worktree_is_forgotten_whatever_the_path_spelling() {
        let db = Database::open_in_memory().unwrap();
        db.with(|c| {
            let p = project_insert(c, "Demo", "C:/x/demo")?;
            let saved = if cfg!(windows) {
                r"C:\x\demo.worktrees\feat"
            } else {
                "/x/demo.worktrees/feat"
            };
            let asked = if cfg!(windows) {
                "c:/x/demo.worktrees/feat/"
            } else {
                "/x/demo.worktrees/feat/"
            };
            c.execute(
                "INSERT INTO git_worktrees (id, project_id, path, branch, created_at, base_branch)
                 VALUES ('w1', ?1, ?2, 'feat', 0, 'develop')",
                rusqlite::params![p.id, saved],
            )?;
            worktree_forget(c, &p.id, "/somewhere/else")?;
            let n = |c: &Connection| -> AppResult<i64> {
                Ok(c.query_row("SELECT COUNT(*) FROM git_worktrees", [], |r| r.get(0))?)
            };
            assert_eq!(n(c)?, 1, "another path is kept");
            worktree_forget(c, &p.id, asked)?;
            assert_eq!(n(c)?, 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn project_crud_and_unique_path() {
        let db = Database::open_in_memory().unwrap();
        db.with(|c| {
            let p = project_insert(c, "Demo", "C:/x/demo")?;
            assert_eq!(p.name, "Demo");
            assert!(matches!(
                project_insert(c, "Dup", "C:/x/demo"),
                Err(AppError::Conflict(_))
            ));
            let u = project_update(c, &p.id, Some("Renamed"), Some("use pnpm"), None)?;
            assert_eq!(u.name, "Renamed");
            assert_eq!(u.instructions, "use pnpm");
            assert_eq!(project_list(c)?.len(), 1);
            project_delete(c, &p.id)?;
            assert!(project_list(c)?.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn session_lifecycle_filter_and_search() {
        let db = Database::open_in_memory().unwrap();
        db.with(|c| {
            let p = project_insert(c, "Alpha", "/tmp/alpha")?;
            for (i, prov) in ["claude-code", "codex", "claude-code"].iter().enumerate() {
                session_insert(
                    c,
                    &NewSession {
                        id: &format!("s{i}"),
                        project_id: Some(&p.id),
                        provider: prov,
                        name: &format!("task {i}"),
                        cwd: "/tmp/alpha",
                        provider_session_id: None,
                        worktree_path: None,
                    },
                )?;
            }
            session_mark_ended(c, "s1", Some(1), "failed")?;
            let f = SessionFilter {
                provider: Some("claude-code".into()),
                ..Default::default()
            };
            assert_eq!(session_list(c, &f)?.len(), 2);
            let f = SessionFilter {
                statuses: Some(vec!["failed".into()]),
                ..Default::default()
            };
            assert_eq!(session_list(c, &f)?[0].id, "s1");
            let f = SessionFilter {
                query: Some("alpha".into()),
                ..Default::default()
            };
            assert_eq!(session_list(c, &f)?.len(), 3, "search matches project name");
            let f = SessionFilter {
                query: Some("100%".into()),
                ..Default::default()
            };
            assert!(
                session_list(c, &f)?.is_empty(),
                "LIKE wildcards are escaped"
            );
            assert_eq!(sessions_marked_live(c)?.len(), 2);
            // deleting the project keeps sessions as history
            project_delete(c, &p.id)?;
            assert!(session_get(c, "s0")?.project_id.is_none());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn settings_roundtrip() {
        let db = Database::open_in_memory().unwrap();
        db.with(|c| {
            setting_set(c, "theme", &serde_json::json!("dark"))?;
            setting_set(c, "theme", &serde_json::json!("light"))?;
            assert_eq!(setting_get(c, "theme")?, Some(serde_json::json!("light")));
            assert_eq!(settings_all(c)?.len(), 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn truncate_respects_char_boundaries() {
        assert_eq!(truncate("héllo", 2), "h…");
        assert_eq!(truncate("abc", 10), "abc");
    }
}
