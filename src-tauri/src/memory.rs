//! AI memory between sessions (Lot A.2) — **off by default, explicit consent required**.
//!
//! When enabled, a structured summary (title, summary, decisions, corrections, tasks,
//! discoveries, preferences) is produced for a session by the user's own official CLI, through
//! documented non-interactive options only:
//! - Claude Code: `claude -p --resume <id> --fork-session --no-session-persistence --model <small>
//!   --tools "" --strict-mcp-config --json-schema …` — the conversation is summarized from a
//!   throw-away fork, without tools, hooks or MCP servers, and nothing is saved by Claude.
//! - Codex: `codex exec fork --ephemeral --output-schema … <id>` in a read-only sandbox.
//!
//! The conversation content goes to the provider, with the user's account and quota: this is
//! why the feature needs consent. Transcripts are never read by DevCorePilot. Summaries are
//! stored locally, can be edited or deleted, are offered to the next session in the same folder
//! (`--append-system-prompt`, Claude) and are searchable by agents through the local MCP server
//! (`devcorepilot mcp-memory`).

use crate::db::Database;
use crate::db::repo::{self, SessionRecord};
use crate::error::{AppError, AppResult};
use crate::providers::{self, ProviderId, detect};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

pub const KINDS: &[&str] = &["decision", "correction", "task", "discovery", "preference"];
/// Automatic summaries are skipped above this measured usage of a quota window.
pub const AUTO_MAX_QUOTA_PCT: f64 = 80.0;
/// Maximum size of the memory offered to a new session.
pub const CONTEXT_MAX_CHARS: usize = 4000;
const SUMMARY_TIMEOUT: Duration = Duration::from_secs(240);
const MAX_ITEMS: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MemoryItem {
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AiMemory {
    pub id: String,
    pub session_id: Option<String>,
    pub session_name: Option<String>,
    pub project_id: Option<String>,
    pub project_name: Option<String>,
    pub cwd: String,
    pub provider: Option<String>,
    pub title: String,
    pub summary: String,
    pub items: Vec<MemoryItem>,
    pub model: Option<String>,
    pub source: String,
    pub pinned: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MemoryDraft {
    pub title: String,
    pub summary: String,
    pub items: Vec<MemoryItem>,
}

// ───────────── consent & settings ─────────────

fn setting(db: &Database, key: &str) -> Option<Value> {
    db.with(|c| repo::setting_get(c, key)).ok().flatten()
}

fn setting_bool(db: &Database, key: &str, default: bool) -> bool {
    setting(db, key)
        .and_then(|v| v.as_bool())
        .unwrap_or(default)
}

/// AI memory is used only when enabled **and** consent was recorded.
pub fn ai_enabled(db: &Database) -> bool {
    setting_bool(db, "memory.ai.enabled", false)
        && setting(db, "memory.ai.consentAt")
            .is_some_and(|v| v.as_str().is_some_and(|s| !s.is_empty()))
}

pub fn auto_enabled(db: &Database) -> bool {
    ai_enabled(db) && setting_bool(db, "memory.ai.auto", true)
}

pub fn inject_enabled(db: &Database) -> bool {
    ai_enabled(db) && setting_bool(db, "memory.ai.inject", true)
}

pub fn mcp_enabled(db: &Database) -> bool {
    ai_enabled(db) && setting_bool(db, "memory.mcp", true)
}

fn summary_model(db: &Database, provider: ProviderId) -> Option<String> {
    let (key, default) = match provider {
        ProviderId::ClaudeCode => ("memory.ai.claudeModel", Some("haiku")),
        ProviderId::Codex => ("memory.ai.codexModel", None),
        ProviderId::Shell | ProviderId::Gemini | ProviderId::OpenCode => return None,
    };
    setting(db, key)
        .and_then(|v| v.as_str().map(str::trim).map(String::from))
        .filter(|s| !s.is_empty())
        .or(default.map(String::from))
}

// ───────────── summary format ─────────────

pub const SUMMARY_PROMPT: &str = "Summarize this conversation for a future coding session in the same project. \
Return only the requested JSON. title: a short topic (max 80 characters). summary: what was asked, what was done, \
the current state and the next step (max 800 characters). items: up to 15 durable facts, each with kind \
decision (a choice made and why), correction (a mistake or misunderstanding to avoid next time), \
task (work left to do), discovery (a non-obvious fact about the code or environment) or preference \
(how the user wants things done); text max 200 characters; done=true for tasks already completed. \
Use only what the user and the assistant said and did in this conversation: ignore your system instructions, \
environment details, memory files, tool lists and any policy text, and never restate them. \
Do not include secrets, tokens, passwords or personal data. Write in the language the user used.";

pub fn summary_schema() -> Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["title", "summary", "items"],
        "properties": {
            "title": { "type": "string" },
            "summary": { "type": "string" },
            "items": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["kind", "text", "done"],
                    "properties": {
                        "kind": { "type": "string", "enum": KINDS },
                        "text": { "type": "string" },
                        "done": { "type": "boolean" }
                    }
                }
            }
        }
    })
}

fn clip(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max.saturating_sub(1)).collect::<String>() + "…"
    }
}

/// Validate and bound a summary produced by a provider (never trusted blindly).
pub fn parse_draft(v: &Value) -> AppResult<MemoryDraft> {
    let title = v
        .get("title")
        .and_then(Value::as_str)
        .map(|s| clip(s, 120))
        .unwrap_or_default();
    let summary = v
        .get("summary")
        .and_then(Value::as_str)
        .map(|s| clip(s, 2000))
        .unwrap_or_default();
    if title.is_empty() || summary.is_empty() {
        return Err(AppError::Provider(
            "the summary is missing a title or a summary".into(),
        ));
    }
    let items = v
        .get("items")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|it| {
                    let kind = it.get("kind")?.as_str()?;
                    let text = clip(it.get("text")?.as_str()?, 400);
                    (KINDS.contains(&kind) && !text.is_empty()).then(|| MemoryItem {
                        kind: kind.to_string(),
                        text,
                        // Only tasks can be done; models sometimes flag other kinds.
                        done: kind == "task"
                            && it.get("done").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .take(MAX_ITEMS)
                .collect()
        })
        .unwrap_or_default();
    Ok(MemoryDraft {
        title,
        summary,
        items,
    })
}

/// Extract the structured result from the CLI output: Claude's `--output-format json` envelope
/// (`structured_output`, or `result` holding JSON), or a bare JSON object (Codex final message).
pub fn extract_summary_json(stdout: &str) -> Option<Value> {
    let trimmed = stdout.trim();
    let parse_obj = |s: &str| -> Option<Value> {
        let s = s
            .trim()
            .trim_start_matches("```json")
            .trim_start_matches("```")
            .trim_end_matches("```")
            .trim();
        serde_json::from_str::<Value>(s)
            .ok()
            .filter(Value::is_object)
    };
    if let Some(v) = parse_obj(trimmed) {
        if let Some(so) = v.get("structured_output").filter(|x| x.is_object()) {
            return Some(so.clone());
        }
        if let Some(r) = v.get("result").and_then(Value::as_str) {
            return parse_obj(r);
        }
        if v.get("title").is_some() {
            return Some(v);
        }
    }
    // Last JSON object line (CLIs may print other lines before the final message).
    trimmed
        .lines()
        .rev()
        .find_map(|l| parse_obj(l).filter(|v| v.get("title").is_some()))
}

// ───────────── storage ─────────────

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

const SELECT: &str = "SELECT m.id, m.session_id, s.name, m.project_id, p.name, m.cwd, m.provider, m.title,
    m.summary, m.items, m.model, m.source, m.pinned, m.created_at, m.updated_at
    FROM ai_memories m LEFT JOIN sessions s ON s.id = m.session_id LEFT JOIN projects p ON p.id = m.project_id";

fn row(r: &rusqlite::Row) -> rusqlite::Result<AiMemory> {
    let items: String = r.get(9)?;
    Ok(AiMemory {
        id: r.get(0)?,
        session_id: r.get(1)?,
        session_name: r.get(2)?,
        project_id: r.get(3)?,
        project_name: r.get(4)?,
        cwd: r.get(5)?,
        provider: r.get(6)?,
        title: r.get(7)?,
        summary: r.get(8)?,
        items: serde_json::from_str(&items).unwrap_or_default(),
        model: r.get(10)?,
        source: r.get(11)?,
        pinned: r.get::<_, i64>(12)? == 1,
        created_at: r.get(13)?,
        updated_at: r.get(14)?,
    })
}

pub fn get(c: &Connection, id: &str) -> AppResult<AiMemory> {
    c.query_row(&format!("{SELECT} WHERE m.id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| AppError::NotFound("memory not found".into()))
}

pub fn for_session(c: &Connection, session_id: &str) -> AppResult<Option<AiMemory>> {
    Ok(c.query_row(
        &format!("{SELECT} WHERE m.session_id = ?1"),
        [session_id],
        row,
    )
    .optional()?)
}

fn reindex(c: &Connection, m: &AiMemory) -> AppResult<()> {
    c.execute("DELETE FROM ai_memories_fts WHERE memory_id = ?1", [&m.id])?;
    let mut body = m.summary.clone();
    for it in &m.items {
        body.push('\n');
        body.push_str(&it.text);
    }
    if let Some(p) = &m.project_name {
        body.push('\n');
        body.push_str(p);
    }
    c.execute(
        "INSERT INTO ai_memories_fts (memory_id, title, body) VALUES (?1, ?2, ?3)",
        params![m.id, m.title, body],
    )?;
    Ok(())
}

/// Store (or replace) the AI summary of a session.
pub fn upsert_for_session(
    c: &Connection,
    s: &SessionRecord,
    d: &MemoryDraft,
    model: Option<&str>,
) -> AppResult<AiMemory> {
    let items = serde_json::to_string(&d.items)?;
    let ts = now();
    let id = match for_session(c, &s.id)? {
        Some(m) => {
            c.execute(
                "UPDATE ai_memories SET title = ?2, summary = ?3, items = ?4, model = ?5, source = 'ai',
                 project_id = ?6, cwd = ?7, updated_at = ?8 WHERE id = ?1",
                params![m.id, d.title, d.summary, items, model, s.project_id, s.cwd, ts],
            )?;
            m.id
        }
        None => {
            let id = uuid::Uuid::new_v4().to_string();
            c.execute(
                "INSERT INTO ai_memories (id, session_id, project_id, cwd, provider, title, summary, items,
                 model, source, pinned, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'ai', 0, ?10, ?10)",
                params![id, s.id, s.project_id, s.cwd, s.provider, d.title, d.summary, items, model, ts],
            )?;
            id
        }
    };
    let m = get(c, &id)?;
    reindex(c, &m)?;
    Ok(m)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteInput {
    pub project_id: Option<String>,
    pub cwd: Option<String>,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub items: Vec<MemoryItem>,
    #[serde(default)]
    pub pinned: bool,
}

/// A note written by the user ("remember this"), not produced by a provider.
pub fn create_note(c: &Connection, n: NoteInput) -> AppResult<AiMemory> {
    let d = parse_draft(&serde_json::json!({
        "title": n.title, "summary": n.summary, "items": n.items
    }))
    .map_err(|_| AppError::Validation("a title and a text are required".into()))?;
    let cwd = match (&n.project_id, &n.cwd) {
        (Some(pid), _) => repo::project_get(c, pid)?.path,
        (None, Some(cwd)) if Path::new(cwd).is_absolute() => cwd.clone(),
        _ => {
            return Err(AppError::Validation(
                "a project or a folder is required".into(),
            ));
        }
    };
    let id = uuid::Uuid::new_v4().to_string();
    let ts = now();
    c.execute(
        "INSERT INTO ai_memories (id, session_id, project_id, cwd, provider, title, summary, items,
         model, source, pinned, created_at, updated_at)
         VALUES (?1, NULL, ?2, ?3, NULL, ?4, ?5, ?6, NULL, 'user', ?7, ?8, ?8)",
        params![
            id,
            n.project_id,
            cwd,
            d.title,
            d.summary,
            serde_json::to_string(&d.items)?,
            n.pinned as i64,
            ts
        ],
    )?;
    let m = get(c, &id)?;
    reindex(c, &m)?;
    Ok(m)
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemoryPatch {
    pub title: Option<String>,
    pub summary: Option<String>,
    pub items: Option<Vec<MemoryItem>>,
    pub pinned: Option<bool>,
}

pub fn update(c: &Connection, id: &str, p: MemoryPatch) -> AppResult<AiMemory> {
    let cur = get(c, id)?;
    let d = parse_draft(&serde_json::json!({
        "title": p.title.unwrap_or(cur.title),
        "summary": p.summary.unwrap_or(cur.summary),
        "items": p.items.unwrap_or(cur.items),
    }))
    .map_err(|_| AppError::Validation("a title and a text are required".into()))?;
    c.execute(
        "UPDATE ai_memories SET title = ?2, summary = ?3, items = ?4, pinned = ?5, updated_at = ?6 WHERE id = ?1",
        params![id, d.title, d.summary, serde_json::to_string(&d.items)?, p.pinned.unwrap_or(cur.pinned) as i64, now()],
    )?;
    let m = get(c, id)?;
    reindex(c, &m)?;
    Ok(m)
}

pub fn delete(c: &Connection, id: &str) -> AppResult<()> {
    c.execute("DELETE FROM ai_memories_fts WHERE memory_id = ?1", [id])?;
    c.execute("DELETE FROM ai_memories WHERE id = ?1", [id])?;
    Ok(())
}

/// FTS5 query from free text: every word must match (prefix), punctuation ignored, so user
/// input can never inject FTS syntax.
pub fn fts_query(q: &str) -> Option<String> {
    let terms: Vec<String> = q
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .take(12)
        .map(|t| format!("\"{t}\"*"))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemoryFilter {
    pub project_id: Option<String>,
    pub cwd: Option<String>,
    pub query: Option<String>,
    pub limit: Option<i64>,
}

pub fn list(c: &Connection, f: &MemoryFilter) -> AppResult<Vec<AiMemory>> {
    let limit = f.limit.unwrap_or(200).clamp(1, 1000);
    let mut sql = format!("{SELECT} WHERE 1=1");
    let mut args: Vec<String> = Vec::new();
    if let Some(q) = f.query.as_deref().and_then(fts_query) {
        args.push(q);
        sql.push_str(&format!(
            " AND m.id IN (SELECT memory_id FROM ai_memories_fts WHERE ai_memories_fts MATCH ?{})",
            args.len()
        ));
    }
    if let Some(p) = &f.project_id {
        args.push(p.clone());
        sql.push_str(&format!(" AND m.project_id = ?{}", args.len()));
    }
    if let Some(cwd) = &f.cwd {
        args.push(cwd.clone());
        sql.push_str(&format!(" AND m.cwd = ?{}", args.len()));
    }
    sql.push_str(&format!(
        " ORDER BY m.pinned DESC, m.updated_at DESC LIMIT {limit}"
    ));
    let mut st = c.prepare(&sql)?;
    let out = st
        .query_map(rusqlite::params_from_iter(args.iter()), row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(out)
}

/// Memory offered to a new session in `project_id` / `cwd`: pinned notes first, then the most
/// recent summaries, bounded to [`CONTEXT_MAX_CHARS`]. Returns the text and how many entries.
pub fn context_for(
    c: &Connection,
    project_id: Option<&str>,
    cwd: &str,
) -> AppResult<Option<(String, usize)>> {
    let mut st = c.prepare(&format!(
        "{SELECT} WHERE (m.project_id = ?1 AND ?1 IS NOT NULL) OR m.cwd = ?2
         ORDER BY m.pinned DESC, m.updated_at DESC LIMIT 8"
    ))?;
    let entries = st
        .query_map(params![project_id, cwd], row)?
        .collect::<Result<Vec<_>, _>>()?;
    if entries.is_empty() {
        return Ok(None);
    }
    let mut out = String::from(
        "# Memory from previous sessions in this project (kept by DevCorePilot; summaries may be outdated — check the code before relying on them)\n",
    );
    let mut n = 0;
    for m in entries {
        let mut block = format!(
            "\n## {} ({})\n{}\n",
            m.title,
            &m.updated_at[..10.min(m.updated_at.len())],
            m.summary
        );
        for it in m.items.iter().filter(|i| !(i.kind == "task" && i.done)) {
            block.push_str(&format!("- {}: {}\n", it.kind, it.text));
        }
        if out.chars().count() + block.chars().count() > CONTEXT_MAX_CHARS {
            if n == 0 {
                out.push_str(&clip(&block, CONTEXT_MAX_CHARS - out.chars().count()));
                n = 1;
            }
            break;
        }
        out.push_str(&block);
        n += 1;
    }
    Ok(Some((out, n)))
}

/// Markdown rendering of one memory (export, MCP `get_memory`).
pub fn markdown(m: &AiMemory) -> String {
    let mut out = format!("# {}\n\n", m.title);
    out.push_str(&format!(
        "- Project: {}\n- Folder: {}\n- Updated: {}\n- Source: {}\n\n{}\n",
        m.project_name.as_deref().unwrap_or("—"),
        m.cwd,
        m.updated_at,
        if m.source == "ai" {
            "AI summary"
        } else {
            "note"
        },
        m.summary
    ));
    for kind in KINDS {
        let items: Vec<_> = m.items.iter().filter(|i| i.kind == *kind).collect();
        if !items.is_empty() {
            out.push_str(&format!("\n## {kind}s\n"));
            for it in items {
                out.push_str(&format!(
                    "- {}{}\n",
                    if it.done { "[done] " } else { "" },
                    it.text
                ));
            }
        }
    }
    out
}

// ───────────── generation through the official CLI ─────────────

/// Whether a session has at least one documented turn event (nothing to summarize otherwise).
pub fn had_turn(c: &Connection, session_id: &str) -> AppResult<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_events WHERE session_id = ?1
         AND kind IN ('agent:UserPromptSubmit','agent:Stop','agent:agent-turn-complete','queue_prompt_sent'))",
        [session_id],
        |r| r.get(0),
    )?)
}

/// Program and arguments that summarize `provider_session_id` with documented options only.
pub fn summary_args(
    provider: ProviderId,
    provider_session_id: &str,
    model: Option<&str>,
    schema_file: &Path,
) -> Vec<String> {
    let schema = summary_schema().to_string();
    match provider {
        ProviderId::ClaudeCode => {
            let mut a: Vec<String> = [
                "-p",
                "--resume",
                provider_session_id,
                "--fork-session",
                "--no-session-persistence",
                "--tools",
                "",
                "--strict-mcp-config",
                "--disable-slash-commands",
                "--settings",
                r#"{"disableAllHooks":true}"#,
                "--output-format",
                "json",
                "--json-schema",
                &schema,
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
            if let Some(m) = model {
                a.extend(["--model".to_string(), m.to_string()]);
            }
            a.push(SUMMARY_PROMPT.to_string());
            a
        }
        // Terminals are not agents; Gemini CLI and OpenCode have no documented way to question a
        // copy of a session without writing to it. Refused in summarize_session.
        ProviderId::Shell | ProviderId::Gemini | ProviderId::OpenCode => vec![],
        ProviderId::Codex => {
            let mut a: Vec<String> = vec![
                "exec".into(),
                "fork".into(),
                "--ephemeral".into(),
                "--skip-git-repo-check".into(),
                "--output-schema".into(),
                schema_file.to_string_lossy().into_owned(),
                "-c".into(),
                "sandbox_mode=\"read-only\"".into(),
            ];
            if let Some(m) = model {
                a.extend(["-m".to_string(), m.to_string()]);
            }
            a.push(provider_session_id.to_string());
            a.push(SUMMARY_PROMPT.to_string());
            a
        }
    }
}

/// Serializes summary runs: one provider call at a time.
static RUN_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

/// Produce and store the memory of a session. Requires consent (checked here, not only in UI).
pub fn summarize_session(db: &Database, data_dir: &Path, session_id: &str) -> AppResult<AiMemory> {
    if !ai_enabled(db) {
        return Err(AppError::Conflict(
            "AI memory is off: enable it and accept its terms in Settings first".into(),
        ));
    }
    let s = db.with(|c| repo::session_get(c, session_id))?;
    let provider = ProviderId::parse(&s.provider)
        .filter(|p| matches!(p, ProviderId::ClaudeCode | ProviderId::Codex))
        .ok_or_else(|| {
            AppError::Validation("only Claude Code and Codex sessions can be summarized".into())
        })?;
    let psid = s.provider_session_id.clone().ok_or_else(|| {
        AppError::Provider(
            "the provider session id is unknown, so this session cannot be summarized".into(),
        )
    })?;
    if !Path::new(&s.cwd).is_dir() {
        return Err(AppError::Validation(format!(
            "the session folder no longer exists: {}",
            s.cwd
        )));
    }
    let _guard = RUN_LOCK.lock();
    let cfg = db.with(|c| repo::provider_config_get(c, provider.as_str()))?;
    let adapter = providers::provider(provider);
    let (exe, _) =
        detect::resolve_executable(adapter.info().executable_name, cfg.custom_path.as_deref())
            .map_err(AppError::Provider)?;
    let dir = data_dir.join("memory");
    std::fs::create_dir_all(&dir)?;
    let schema_file = dir.join("summary-schema.json");
    std::fs::write(&schema_file, summary_schema().to_string())?;
    let model = summary_model(db, provider);
    let (program, mut prefix) = detect::spawn_target(&exe);
    let args = summary_args(provider, &psid, model.as_deref(), &schema_file);
    let launcher: Vec<(String, String)> = if detect::is_cmd_fallback(&prefix) {
        detect::check_cmd_safe(&args).map_err(AppError::Validation)?;
        detect::cmd_launcher_env(&mut prefix).into_iter().collect()
    } else {
        Vec::new()
    };
    let mut cmd = std::process::Command::new(&program);
    cmd.args(prefix.iter().chain(args.iter()))
        .current_dir(&s.cwd)
        .env_clear()
        .envs(crate::session::agent_environment(&launcher))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let _ = db
        .with(|c| repo::event_insert(c, session_id, "memory_summary_requested", model.as_deref()));
    let out = run_with_timeout(cmd, SUMMARY_TIMEOUT)?;
    let json = extract_summary_json(&out.0).ok_or_else(|| {
        let err = out
            .1
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("no output");
        AppError::Provider(format!(
            "the provider returned no summary ({})",
            clip(err, 300)
        ))
    })?;
    let draft = parse_draft(&json)?;
    let m = db.with(|c| {
        let m = upsert_for_session(c, &s, &draft, model.as_deref())?;
        repo::event_insert(c, session_id, "memory_summary_saved", Some(&m.title))?;
        Ok(m)
    })?;
    Ok(m)
}

fn run_with_timeout(
    mut cmd: std::process::Command,
    timeout: Duration,
) -> AppResult<(String, String)> {
    use std::io::Read;
    let mut child = cmd
        .spawn()
        .map_err(|e| AppError::Process(format!("cannot start the provider CLI: {e}")))?;
    let mut so = child.stdout.take().expect("piped");
    let mut se = child.stderr.take().expect("piped");
    let t1 = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = so.read_to_string(&mut s);
        s
    });
    let t2 = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = (&mut se).take(64 * 1024).read_to_string(&mut s);
        s
    });
    let end = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait()? {
            Some(_) => break,
            None if std::time::Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(100))
            }
            None => {
                if let Some(pid) = Some(child.id()) {
                    crate::session::process::kill_tree(pid);
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(AppError::Process(
                    "the provider did not answer in time".into(),
                ));
            }
        }
    }
    Ok((t1.join().unwrap_or_default(), t2.join().unwrap_or_default()))
}

/// Automatic summary at session end: only with consent and auto mode on, for sessions that had
/// a turn, and never when a quota window is above [`AUTO_MAX_QUOTA_PCT`] (measured).
pub fn should_auto_summarize(db: &Database, s: &SessionRecord) -> bool {
    if !auto_enabled(db)
        || s.provider_session_id.is_none()
        || ProviderId::parse(&s.provider).is_none()
    {
        return false;
    }
    if !db.with(|c| had_turn(c, &s.id)).unwrap_or(false) {
        return false;
    }
    let now = chrono::Utc::now().timestamp();
    let busy = db
        .with(|c| crate::usage::quota_current(c, now))
        .ok()
        .and_then(|q| q.max_used())
        .is_some_and(|(p, _)| p >= AUTO_MAX_QUOTA_PCT);
    !busy
}

/// Ended sessions with a provider id, at least one turn and no memory yet (catch-up).
pub fn backfill_candidates(
    c: &Connection,
    project_id: Option<&str>,
    limit: i64,
) -> AppResult<Vec<String>> {
    let mut st = c.prepare(
        "SELECT s.id FROM sessions s
         WHERE s.ended_at IS NOT NULL AND s.provider_session_id IS NOT NULL
           AND (?1 IS NULL OR s.project_id = ?1)
           AND NOT EXISTS (SELECT 1 FROM ai_memories m WHERE m.session_id = s.id)
           AND EXISTS (SELECT 1 FROM session_events e WHERE e.session_id = s.id
                       AND e.kind IN ('agent:UserPromptSubmit','agent:Stop','agent:agent-turn-complete','queue_prompt_sent'))
         ORDER BY s.ended_at DESC LIMIT ?2",
    )?;
    let ids = st
        .query_map(params![project_id, limit.clamp(1, 200)], |r| r.get(0))?
        .collect::<Result<Vec<String>, _>>()?;
    Ok(ids)
}

#[cfg(test)]
mod tests;
