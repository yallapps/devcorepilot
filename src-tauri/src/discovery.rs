//! Sessions started outside DevCorePilot (Lot A.5).
//!
//! Sources, from the most to the least official:
//! - **Claude Code, running sessions**: `claude agents --json` (documented CLI output: pid, cwd,
//!   kind, startedAt, sessionId, name, status).
//! - **Claude Code, history**: transcript files `<config>/projects/<dir>/<session-id>.jsonl`. The
//!   location is documented, the line format is not: only the title, folder and first prompt are
//!   read, from the first 256 KB, and entries are flagged `best-effort`.
//! - **Codex, history**: rollout files `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` (observed
//!   format, already used best effort by TD-008): `session_meta` + first user message.
//!
//! Resuming always goes through the providers' documented `--resume` / `resume` / `fork`.

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::providers::{self, ProviderId, codex, detect};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const HEAD_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExternalSession {
    pub provider: ProviderId,
    pub provider_session_id: String,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub first_prompt: Option<String>,
    /// RFC 3339.
    pub updated_at: Option<String>,
    /// Running right now (Claude: listed by `claude agents --json`).
    pub active: bool,
    pub pid: Option<u32>,
    /// `interactive` | `background` (Claude).
    pub kind: Option<String>,
    /// `idle` | `busy` (Claude).
    pub status: Option<String>,
    /// `documented` (CLI output) or `best-effort` (file contents).
    pub confidence: &'static str,
    pub source: &'static str,
    /// Registered DevCorePilot project for this folder, if any.
    pub project_id: Option<String>,
}

fn clip(s: &str, n: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= n {
        s
    } else {
        s.chars().take(n - 1).collect::<String>() + "…"
    }
}

fn rfc3339(t: SystemTime) -> Option<String> {
    let d = t.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    chrono::DateTime::from_timestamp(d.as_secs() as i64, 0)
        .map(|x| x.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

fn is_session_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Lines of the first `HEAD_BYTES` of a file, parsed as JSON (invalid lines skipped).
fn head_json(path: &Path) -> Vec<Value> {
    let Ok(f) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let mut buf = String::new();
    let _ = f.take(HEAD_BYTES).read_to_string(&mut buf);
    buf.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect()
}

fn text_of(content: &Value) -> Option<String> {
    match content {
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => parts.iter().find_map(|p| {
            p.get("text")
                .and_then(Value::as_str)
                .filter(|t| !t.trim().is_empty())
                .map(String::from)
        }),
        _ => None,
    }
}

/// Text that is not a real user prompt (injected context, command wrappers).
fn is_noise(t: &str) -> bool {
    let t = t.trim_start();
    t.is_empty()
        || t.starts_with('<')
        || t.starts_with("Caveat:")
        || t.starts_with("[Request interrupted")
}

// ───────────── Claude ─────────────

/// Parse `claude agents --json` (documented output).
pub fn parse_claude_agents(json: &str) -> Vec<ExternalSession> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|v| {
            let id = v.get("sessionId")?.as_str()?;
            is_session_id(id).then(|| ExternalSession {
                provider: ProviderId::ClaudeCode,
                provider_session_id: id.to_string(),
                cwd: v.get("cwd").and_then(Value::as_str).map(String::from),
                title: v.get("name").and_then(Value::as_str).map(|s| clip(s, 120)),
                first_prompt: None,
                updated_at: v
                    .get("startedAt")
                    .and_then(Value::as_i64)
                    .and_then(chrono::DateTime::from_timestamp_millis)
                    .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)),
                active: true,
                pid: v.get("pid").and_then(Value::as_u64).map(|p| p as u32),
                kind: v.get("kind").and_then(Value::as_str).map(String::from),
                status: v.get("status").and_then(Value::as_str).map(String::from),
                confidence: "documented",
                source: "claude agents --json",
                project_id: None,
            })
        })
        .collect()
}

/// Run `claude agents --json` with the user's resolved executable.
pub fn claude_active(db: &Database) -> AppResult<Vec<ExternalSession>> {
    let cfg = db.with(|c| crate::db::repo::provider_config_get(c, "claude-code"))?;
    let (exe, _) = detect::resolve_executable(
        providers::provider(ProviderId::ClaudeCode)
            .info()
            .executable_name,
        cfg.custom_path.as_deref(),
    )
    .map_err(AppError::Provider)?;
    let (program, prefix) = detect::spawn_target(&exe);
    let mut cmd = std::process::Command::new(&program);
    cmd.args(prefix.iter())
        .args(["agents", "--json"])
        .env_clear()
        .envs(crate::session::agent_environment(&[]))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| AppError::Process(format!("cannot run claude agents: {e}")))?;
    let mut out = child.stdout.take().expect("piped");
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = (&mut out).take(8 * 1024 * 1024).read_to_string(&mut s);
        s
    });
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while child.try_wait()?.is_none() {
        if std::time::Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::Process(
                "claude agents did not answer in time".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(parse_claude_agents(&reader.join().unwrap_or_default()))
}

fn claude_config_dir() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| providers::home_dir().map(|h| h.join(".claude")))
}

/// Best-effort reading of one Claude transcript's head.
pub fn read_claude_transcript(path: &Path) -> Option<ExternalSession> {
    let id = path.file_stem()?.to_str()?.to_string();
    if uuid::Uuid::parse_str(&id).is_err() {
        return None;
    }
    let (mut cwd, mut title, mut prompt) = (None, None, None);
    for v in head_json(path) {
        if title.is_none()
            && let Some(t) = v.get("customTitle").and_then(Value::as_str)
        {
            title = Some(clip(t, 120));
        }
        if cwd.is_none()
            && let Some(c) = v.get("cwd").and_then(Value::as_str)
        {
            cwd = Some(c.to_string());
        }
        if prompt.is_none()
            && v.get("type").and_then(Value::as_str) == Some("user")
            && v.get("isSidechain").and_then(Value::as_bool) != Some(true)
            && let Some(t) = v
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(text_of)
            && !is_noise(&t)
        {
            prompt = Some(clip(&t, 200));
        }
        if cwd.is_some() && title.is_some() && prompt.is_some() {
            break;
        }
    }
    // A transcript with neither a folder nor a prompt is not a usable conversation.
    if cwd.is_none() && prompt.is_none() {
        return None;
    }
    let updated_at = std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()
        .and_then(rfc3339);
    Some(ExternalSession {
        provider: ProviderId::ClaudeCode,
        provider_session_id: id,
        cwd,
        title,
        first_prompt: prompt,
        updated_at,
        active: false,
        pid: None,
        kind: None,
        status: None,
        confidence: "best-effort",
        source: "Claude transcript file",
        project_id: None,
    })
}

/// Most recently modified Claude transcripts (top-level `*.jsonl` of each project folder).
pub fn claude_history(config_dir: &Path, limit: usize) -> Vec<ExternalSession> {
    let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
    let Ok(projects) = std::fs::read_dir(config_dir.join("projects")) else {
        return Vec::new();
    };
    for dir in projects.flatten().filter(|d| d.path().is_dir()) {
        let Ok(rd) = std::fs::read_dir(dir.path()) else {
            continue;
        };
        for f in rd.flatten() {
            let p = f.path();
            if p.extension().is_some_and(|x| x == "jsonl")
                && let Ok(t) = f.metadata().and_then(|m| m.modified())
            {
                files.push((t, p));
            }
        }
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files
        .into_iter()
        .filter_map(|(_, p)| read_claude_transcript(&p))
        .take(limit)
        .collect()
}

// ───────────── Codex ─────────────

/// Best-effort reading of one Codex rollout's head.
pub fn read_codex_rollout(path: &Path) -> Option<ExternalSession> {
    let lines = head_json(path);
    let meta = lines.first()?;
    if meta.get("type")?.as_str()? != "session_meta" {
        return None;
    }
    let payload = meta.get("payload")?;
    let id = payload
        .get("id")
        .or_else(|| payload.get("session_id"))?
        .as_str()?;
    if !is_session_id(id) {
        return None;
    }
    let prompt = lines.iter().skip(1).find_map(|v| {
        let p = v.get("payload")?;
        let t = if p.get("type").and_then(Value::as_str) == Some("user_message") {
            p.get("message").and_then(Value::as_str).map(String::from)
        } else if p.get("role").and_then(Value::as_str) == Some("user") {
            p.get("content").and_then(text_of)
        } else {
            None
        }?;
        (!is_noise(&t)).then(|| clip(&t, 200))
    });
    Some(ExternalSession {
        provider: ProviderId::Codex,
        provider_session_id: id.to_string(),
        cwd: payload.get("cwd").and_then(Value::as_str).map(String::from),
        title: None,
        first_prompt: prompt,
        updated_at: std::fs::metadata(path)
            .ok()?
            .modified()
            .ok()
            .and_then(rfc3339),
        active: false,
        pid: None,
        kind: None,
        status: None,
        confidence: "best-effort",
        source: "Codex rollout file",
        project_id: None,
    })
}

/// Newest rollouts first: year → month → day folders in descending order.
pub fn codex_history(sessions_root: &Path, limit: usize) -> Vec<ExternalSession> {
    fn sorted_desc(dir: &Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|rd| rd.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        v.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
        v
    }
    let mut out = Vec::new();
    for y in sorted_desc(sessions_root)
        .into_iter()
        .filter(|p| p.is_dir())
    {
        for m in sorted_desc(&y).into_iter().filter(|p| p.is_dir()) {
            for d in sorted_desc(&m).into_iter().filter(|p| p.is_dir()) {
                for f in sorted_desc(&d) {
                    let is_rollout = f
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("rollout-"));
                    if is_rollout && let Some(s) = read_codex_rollout(&f) {
                        out.push(s);
                        if out.len() >= limit {
                            return out;
                        }
                    }
                }
            }
        }
    }
    out
}

// ───────────── merge ─────────────

pub fn same_path(a: &str, b: &str) -> bool {
    let n = |p: &str| {
        let s = p.replace('\\', "/").trim_end_matches('/').to_string();
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    n(a) == n(b)
}

/// Merge sources: active entries win, history fills titles; sessions already managed by
/// DevCorePilot are left out; folders are matched to registered projects.
pub fn merge(
    active: Vec<ExternalSession>,
    history: Vec<ExternalSession>,
    known: &HashSet<String>,
    projects: &[(String, String)],
) -> Vec<ExternalSession> {
    let mut by_id: HashMap<String, ExternalSession> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for s in active.into_iter().chain(history) {
        if known.contains(&s.provider_session_id) {
            continue;
        }
        let key = s.provider_session_id.clone();
        match by_id.get_mut(&key) {
            Some(cur) => {
                cur.title = cur.title.clone().or(s.title);
                cur.first_prompt = cur.first_prompt.clone().or(s.first_prompt);
                cur.cwd = cur.cwd.clone().or(s.cwd);
            }
            None => {
                order.push(key.clone());
                by_id.insert(key, s);
            }
        }
    }
    let mut out: Vec<ExternalSession> =
        order.into_iter().filter_map(|k| by_id.remove(&k)).collect();
    for s in &mut out {
        s.project_id = s.cwd.as_deref().and_then(|cwd| {
            projects
                .iter()
                .find(|(_, p)| same_path(p, cwd))
                .map(|(id, _)| id.clone())
        });
    }
    out.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then(b.updated_at.cmp(&a.updated_at))
    });
    out
}

/// Everything DevCorePilot can see outside itself.
pub fn list(db: &Database, limit: usize) -> AppResult<(Vec<ExternalSession>, Vec<String>)> {
    let mut warnings = Vec::new();
    let active = match claude_active(db) {
        Ok(v) => v,
        Err(e) => {
            warnings.push(format!("Claude Code running sessions unavailable: {e}"));
            Vec::new()
        }
    };
    let mut history = claude_config_dir()
        .map(|d| claude_history(&d, limit))
        .unwrap_or_default();
    if let Some(root) = codex::codex_home().map(|h| h.join("sessions")) {
        history.extend(codex_history(&root, limit));
    }
    let (known, projects) = db.with(|c| {
        let mut st = c.prepare(
            "SELECT provider_session_id FROM sessions WHERE provider_session_id IS NOT NULL",
        )?;
        let known = st
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<HashSet<_>, _>>()?;
        let projects = crate::db::repo::project_list(c)?
            .into_iter()
            .map(|p| (p.id, p.path))
            .collect::<Vec<_>>();
        Ok((known, projects))
    })?;
    Ok((merge(active, history, &known, &projects), warnings))
}

#[cfg(test)]
mod tests;
