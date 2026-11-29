//! Local MCP server exposing the AI memory to agents: `devcorepilot mcp-memory --data-dir <dir>`.
//!
//! Model Context Protocol over stdio (newline-delimited JSON-RPC 2.0). Read-only: the database
//! is opened read-only, and the only tools are searches. Agents launched by DevCorePilot get it
//! through documented options (Claude `--mcp-config`, Codex `-c mcp_servers.<name>.*`), only when
//! AI memory is enabled with consent. Tool calls still go through each agent's own permission
//! prompts — DevCorePilot never approves them.

use crate::db::Database;
use crate::memory::{self, MemoryFilter};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

pub const SERVER_NAME: &str = "devcorepilot-memory";
const DEFAULT_PROTOCOL: &str = "2025-06-18";

/// Entry point of the `mcp-memory` subcommand.
pub fn run_mcp(args: &[String]) -> i32 {
    let Some(data_dir) = args
        .iter()
        .position(|a| a == "--data-dir")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
    else {
        eprintln!("usage: devcorepilot mcp-memory --data-dir <dir>");
        return 2;
    };
    let server = Server::new(&data_dir);
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(resp) = server.handle_line(&line) {
            let _ = writeln!(stdout, "{resp}");
            let _ = stdout.flush();
        }
    }
    0
}

pub struct Server {
    db: Result<Database, String>,
    cwd: String,
}

impl Server {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            db: Database::open_read_only(&data_dir.join("devcorepilot.db"))
                .map_err(|e| e.to_string()),
            cwd: std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }

    #[cfg(test)]
    pub fn with_db(db: Database, cwd: &str) -> Self {
        Self {
            db: Ok(db),
            cwd: cwd.into(),
        }
    }

    /// Handle one JSON-RPC message; `None` for notifications.
    pub fn handle_line(&self, line: &str) -> Option<String> {
        let msg: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => return Some(error(Value::Null, -32700, "parse error").to_string()),
        };
        let id = msg.get("id").cloned()?; // notifications have no id
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let resp = match method {
            "initialize" => ok(
                id,
                json!({
                    "protocolVersion": params.get("protocolVersion").and_then(Value::as_str).unwrap_or(DEFAULT_PROTOCOL),
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
                    "instructions": "Search the user's DevCorePilot memory: summaries of previous coding sessions (decisions, corrections, tasks, discoveries, preferences) and notes. Read-only. Summaries may be outdated: check the code."
                }),
            ),
            "ping" => ok(id, json!({})),
            "tools/list" => ok(id, json!({ "tools": tools() })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                match self.call(name, &args) {
                    Ok(text) => ok(
                        id,
                        json!({ "content": [{ "type": "text", "text": text }], "isError": false }),
                    ),
                    Err(e) => ok(
                        id,
                        json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
                    ),
                }
            }
            _ => error(id, -32601, "method not found"),
        };
        Some(resp.to_string())
    }

    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        let db = self
            .db
            .as_ref()
            .map_err(|e| format!("memory database unavailable: {e}"))?;
        let limit = args
            .get("limit")
            .and_then(Value::as_i64)
            .unwrap_or(10)
            .clamp(1, 50);
        let lines = |v: Vec<memory::AiMemory>| -> String {
            if v.is_empty() {
                return "No matching memory.".into();
            }
            v.iter()
                .map(|m| {
                    format!(
                        "- [{}] {} — {} ({}, {}): {}",
                        m.id,
                        &m.updated_at[..10.min(m.updated_at.len())],
                        m.title,
                        m.project_name.as_deref().unwrap_or("no project"),
                        m.cwd,
                        m.summary.chars().take(240).collect::<String>()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        match name {
            "search_memory" => {
                let q = args
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if q.is_empty() {
                    return Err("`query` is required".into());
                }
                db.with(|c| {
                    memory::list(
                        c,
                        &MemoryFilter {
                            query: Some(q.into()),
                            limit: Some(limit),
                            ..Default::default()
                        },
                    )
                })
                .map(lines)
                .map_err(|e| e.to_string())
            }
            "recent_memory" => {
                let cwd = args
                    .get("cwd")
                    .and_then(Value::as_str)
                    .unwrap_or(&self.cwd)
                    .to_string();
                db.with(|c| {
                    memory::list(
                        c,
                        &MemoryFilter {
                            cwd: Some(cwd),
                            limit: Some(limit),
                            ..Default::default()
                        },
                    )
                })
                .map(lines)
                .map_err(|e| e.to_string())
            }
            "get_memory" => {
                let id = args.get("id").and_then(Value::as_str).unwrap_or("");
                db.with(|c| memory::get(c, id))
                    .map(|m| memory::markdown(&m))
                    .map_err(|e| e.to_string())
            }
            _ => Err(format!("unknown tool: {name}")),
        }
    }
}

fn tools() -> Value {
    json!([
        {
            "name": "search_memory",
            "description": "Full-text search (accent-insensitive, prefix) in summaries of the user's previous coding sessions and notes, across all projects.",
            "inputSchema": { "type": "object", "properties": {
                "query": { "type": "string", "description": "Words to look for" },
                "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
            }, "required": ["query"] },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "recent_memory",
            "description": "Most recent memories for a folder (default: the current working directory), pinned notes first.",
            "inputSchema": { "type": "object", "properties": {
                "cwd": { "type": "string" },
                "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
            } },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "get_memory",
            "description": "Full content of one memory (decisions, corrections, tasks, discoveries, preferences).",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] },
            "annotations": { "readOnlyHint": true }
        }
    ])
}

fn ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::repo::{self, NewSession};

    #[test]
    fn speaks_mcp_and_searches_read_only() {
        let db = Database::open_in_memory().unwrap();
        let dir = std::env::temp_dir().to_string_lossy().into_owned();
        let id = uuid::Uuid::new_v4().to_string();
        let mem_id = db
            .with(|c| {
                repo::session_insert(c, &NewSession {
                    id: &id, project_id: None, provider: "claude-code", name: "s", cwd: &dir,
                    provider_session_id: Some("p"), worktree_path: None,
                })?;
                let s = repo::session_get(c, &id)?;
                let d = memory::parse_draft(&json!({ "title": "Payment retries", "summary": "Exponential backoff added", "items": [] }))?;
                Ok(memory::upsert_for_session(c, &s, &d, None)?.id)
            })
            .unwrap();
        let srv = Server::with_db(db, &dir);
        let call = |m: Value| -> Value {
            serde_json::from_str(&srv.handle_line(&m.to_string()).unwrap()).unwrap()
        };

        let init = call(
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }),
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(init["result"]["serverInfo"]["name"], SERVER_NAME);
        assert!(
            srv.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
                .is_none()
        );
        let list = call(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 3);

        let found = call(
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "search_memory", "arguments": { "query": "backof" } } }),
        );
        let text = found["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("Payment retries") && text.contains(&mem_id),
            "{text}"
        );
        let recent = call(
            json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "recent_memory", "arguments": {} } }),
        );
        assert!(
            recent["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Payment retries")
        );
        let full = call(
            json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "get_memory", "arguments": { "id": mem_id } } }),
        );
        assert!(
            full["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("# Payment retries")
        );
        let bad = call(
            json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": { "name": "search_memory", "arguments": {} } }),
        );
        assert_eq!(bad["result"]["isError"], true);
        let unknown = call(json!({ "jsonrpc": "2.0", "id": 7, "method": "nope" }));
        assert_eq!(unknown["error"]["code"], -32601);
        let parse: Value = serde_json::from_str(&srv.handle_line("not json").unwrap()).unwrap();
        assert_eq!(parse["error"]["code"], -32700);
    }

    #[test]
    fn read_only_database_refuses_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devcorepilot.db");
        Database::open(&path).unwrap();
        let ro = Database::open_read_only(&path).unwrap();
        assert!(ro.with(|c| repo::setting_set(c, "x", &json!(1))).is_err());
    }
}
