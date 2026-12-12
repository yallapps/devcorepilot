//! A session's conversation, readable in the app: what was asked, which tools ran, what the agent
//! answered, to find where one was.
//!
//! Two sources, never mixed:
//! - **measured**: the turns DevCorePilot saw through the agents' documented events (prompt on
//!   `UserPromptSubmit`, tool on `PostToolUse`, final answer on `Stop` / `agent-turn-complete`),
//!   kept in the activity log (texts shortened to 2 000 characters);
//! - **estimated**: the whole Claude Code conversation, from its transcript file. The file's
//!   location is documented, its line format is not: read best effort and flagged as such.

use crate::db::repo::SessionEvent;
use crate::providers::{self, permission_ask};
use serde::Serialize;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

/// Turns kept (the most recent ones).
const MAX_TURNS: usize = 300;
/// Characters kept per prompt and per answer.
const MAX_TEXT: usize = 20_000;
/// Transcript bytes read at most.
const MAX_TRANSCRIPT: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub prompt: Option<String>,
    /// Tools the agent used in this turn ("Edit — src/a.rs").
    pub tools: Vec<String>,
    pub answer: Option<String>,
    pub at: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub turns: Vec<Turn>,
    /// "events" (measured) or "transcript" (estimated).
    pub source: &'static str,
    pub measured: bool,
    /// The whole conversation can be read from Claude Code's transcript file.
    pub transcript_available: bool,
    /// Older turns were left out.
    pub truncated: bool,
}

fn cut(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

fn keep_last(mut turns: Vec<Turn>) -> (Vec<Turn>, bool) {
    let truncated = turns.len() > MAX_TURNS;
    if truncated {
        turns.drain(..turns.len() - MAX_TURNS);
    }
    (turns, truncated)
}

/// Turns from the activity log (events in any order; oldest first in the result).
pub fn from_events(events: &[SessionEvent]) -> (Vec<Turn>, bool) {
    let mut ev: Vec<&SessionEvent> = events.iter().collect();
    ev.sort_by_key(|e| e.id);
    let mut turns: Vec<Turn> = Vec::new();
    for e in ev {
        let detail = e.detail.as_deref().filter(|d| !d.trim().is_empty());
        match e.kind.as_str() {
            "agent:UserPromptSubmit" => turns.push(Turn {
                prompt: detail.map(str::to_string),
                at: Some(e.created_at.clone()),
                ..Default::default()
            }),
            "agent:PostToolUse" => {
                if let Some(d) = detail {
                    if turns.is_empty() {
                        turns.push(Turn {
                            at: Some(e.created_at.clone()),
                            ..Default::default()
                        });
                    }
                    turns.last_mut().unwrap().tools.push(d.to_string());
                }
            }
            "agent:Stop" | "agent:agent-turn-complete" => {
                if let Some(d) = detail {
                    match turns.last_mut() {
                        Some(t) if t.answer.is_none() => t.answer = Some(d.to_string()),
                        _ => turns.push(Turn {
                            answer: Some(d.to_string()),
                            at: Some(e.created_at.clone()),
                            ..Default::default()
                        }),
                    }
                }
            }
            _ => {}
        }
    }
    keep_last(turns)
}

/// `"Edit — src/a.rs"` for a tool call (same fields as a permission request).
pub fn tool_label(name: &str, input: Option<&Value>, cwd: Option<&str>) -> String {
    let mut p = serde_json::json!({ "tool_name": name });
    if let Some(i) = input {
        p["tool_input"] = i.clone();
    }
    match permission_ask(&p) {
        Some(a) => match a.detail {
            Some(d) => {
                let d = cwd.map(|c| providers::relative_detail(&d, c)).unwrap_or(d);
                format!("{} — {d}", a.tool)
            }
            None => a.tool,
        },
        None => name.to_string(),
    }
}

fn is_noise(t: &str) -> bool {
    let t = t.trim_start();
    t.is_empty()
        || t.starts_with('<')
        || t.starts_with("Caveat:")
        || t.starts_with("[Request interrupted")
}

/// Whole Claude Code conversation from its transcript (best effort: undocumented line format).
/// Side conversations (subagents), injected context and tool results are left out.
pub fn from_claude_transcript(path: &Path) -> Option<(Vec<Turn>, bool)> {
    let f = std::fs::File::open(path).ok()?;
    let reader = BufReader::new(f.take(MAX_TRANSCRIPT));
    let mut turns: Vec<Turn> = Vec::new();
    let mut cwd: Option<String> = None;
    for line in reader.lines() {
        let Ok(line) = line else { break };
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if v.get("isSidechain").and_then(Value::as_bool) == Some(true)
            || v.get("isMeta").and_then(Value::as_bool) == Some(true)
            || v.get("isCompactSummary").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        if cwd.is_none() {
            cwd = v.get("cwd").and_then(Value::as_str).map(str::to_string);
        }
        let at = v
            .get("timestamp")
            .and_then(Value::as_str)
            .map(str::to_string);
        let content = v.get("message").and_then(|m| m.get("content"));
        match v.get("type").and_then(Value::as_str) {
            Some("user") => {
                let text = match content {
                    Some(Value::String(s)) => Some(s.clone()),
                    Some(Value::Array(parts)) => {
                        let texts: Vec<&str> = parts
                            .iter()
                            .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
                            .filter_map(|p| p.get("text").and_then(Value::as_str))
                            .collect();
                        (!texts.is_empty()).then(|| texts.join("\n"))
                    }
                    _ => None,
                };
                if let Some(t) = text.filter(|t| !is_noise(t)) {
                    turns.push(Turn {
                        prompt: Some(cut(&t, MAX_TEXT)),
                        at,
                        ..Default::default()
                    });
                }
            }
            Some("assistant") => {
                let Some(Value::Array(parts)) = content else {
                    continue;
                };
                if turns.is_empty() {
                    turns.push(Turn {
                        at,
                        ..Default::default()
                    });
                }
                let turn = turns.last_mut().unwrap();
                for p in parts {
                    match p.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            if let Some(t) = p
                                .get("text")
                                .and_then(Value::as_str)
                                .filter(|t| !t.trim().is_empty())
                            {
                                let joined = match &turn.answer {
                                    Some(a) => format!("{a}\n\n{t}"),
                                    None => t.to_string(),
                                };
                                turn.answer = Some(cut(&joined, MAX_TEXT));
                            }
                        }
                        Some("tool_use") => {
                            if let Some(name) = p.get("name").and_then(Value::as_str) {
                                turn.tools
                                    .push(tool_label(name, p.get("input"), cwd.as_deref()));
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Some(keep_last(turns))
}

/// The transcript of a Claude Code conversation, from its documented location
/// `<config>/projects/<folder>/<session-id>.jsonl`. Only a UUID is accepted as id.
pub fn claude_transcript_path(provider_session_id: &str) -> Option<PathBuf> {
    uuid::Uuid::parse_str(provider_session_id).ok()?;
    let config = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| providers::home_dir().map(|h| h.join(".claude")))?;
    let file = format!("{provider_session_id}.jsonl");
    std::fs::read_dir(config.join("projects"))
        .ok()?
        .flatten()
        .map(|d| d.path().join(&file))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(id: i64, kind: &str, detail: Option<&str>) -> SessionEvent {
        SessionEvent {
            id,
            session_id: "s".into(),
            kind: kind.into(),
            detail: detail.map(str::to_string),
            created_at: format!("2026-12-12T10:00:{id:02}Z"),
        }
    }

    #[test]
    fn turns_come_from_documented_events_in_order() {
        let events = vec![
            ev(5, "agent:Stop", Some("Tests pass.")),
            ev(1, "started", Some("claude")),
            ev(2, "agent:UserPromptSubmit", Some("fix the tests")),
            ev(3, "agent:PostToolUse", Some("Edit — src/a.rs")),
            ev(4, "agent:PostToolUse", None),
            ev(6, "agent:UserPromptSubmit", Some("now commit")),
        ];
        let (t, truncated) = from_events(&events);
        assert!(!truncated);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].prompt.as_deref(), Some("fix the tests"));
        assert_eq!(t[0].tools, vec!["Edit — src/a.rs".to_string()]);
        assert_eq!(t[0].answer.as_deref(), Some("Tests pass."));
        assert_eq!(
            (t[1].prompt.as_deref(), t[1].answer.as_deref()),
            (Some("now commit"), None)
        );
    }

    #[test]
    fn claude_transcript_is_read_without_side_conversations_and_tool_results() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("t.jsonl");
        let lines = [
            r#"{"type":"user","cwd":"C:/app","timestamp":"t1","message":{"role":"user","content":"fix the build"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Looking."},{"type":"tool_use","name":"Edit","input":{"file_path":"C:/app/src/a.rs","old_string":"x"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"ok"}]}}"#,
            r#"{"type":"user","isSidechain":true,"message":{"content":"subagent prompt"}}"#,
            r#"{"type":"user","isMeta":true,"message":{"content":"<command-name>/clear</command-name>"}}"#,
            r#"not json"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Fixed."}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"text","text":"thanks"}]}}"#,
        ];
        std::fs::write(&p, lines.join("\n")).unwrap();
        let (t, _) = from_claude_transcript(&p).unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].prompt.as_deref(), Some("fix the build"));
        assert_eq!(t[0].at.as_deref(), Some("t1"));
        assert_eq!(t[0].tools, vec!["Edit — src/a.rs".to_string()]);
        assert_eq!(t[0].answer.as_deref(), Some("Looking.\n\nFixed."));
        assert_eq!(t[1].prompt.as_deref(), Some("thanks"));
    }

    #[test]
    fn only_a_uuid_names_a_transcript() {
        assert!(claude_transcript_path("../../secrets").is_none());
        assert!(claude_transcript_path("abc").is_none());
    }

    #[test]
    fn long_conversations_keep_the_latest_turns() {
        let events: Vec<SessionEvent> = (0..(MAX_TURNS as i64 + 5))
            .map(|i| ev(i, "agent:UserPromptSubmit", Some("p")))
            .collect();
        let (t, truncated) = from_events(&events);
        assert!(truncated);
        assert_eq!(t.len(), MAX_TURNS);
    }
}
