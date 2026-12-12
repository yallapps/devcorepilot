//! Claude Code configuration of a project, at a glance (point 7): memory files (`CLAUDE.md`),
//! custom commands, skills and subagents under `.claude/`, MCP servers declared in `.mcp.json`,
//! settings files. Documented locations only; read only.
//!
//! Secrets: an MCP server's `env` / `headers` may hold keys. Only server names and transport are
//! read; nothing else of `.mcp.json` leaves this module.

use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

const MAX_ITEMS: usize = 200;
const MAX_HEAD: usize = 16 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConfigFile {
    /// Path relative to the project folder, with `/`.
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConfigItem {
    pub name: String,
    pub path: String,
    /// `description:` of the file's front matter, when present.
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct McpServer {
    pub name: String,
    /// "stdio", "http", "sse" or "unknown".
    pub transport: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UserLevel {
    pub commands: usize,
    pub skills: usize,
    pub agents: usize,
    pub memory_file: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeConfig {
    pub memory_files: Vec<ConfigFile>,
    pub commands: Vec<ConfigItem>,
    pub skills: Vec<ConfigItem>,
    pub agents: Vec<ConfigItem>,
    pub mcp_servers: Vec<McpServer>,
    pub settings_files: Vec<ConfigFile>,
    /// Same kinds of items in the user's own Claude folder (counts only).
    pub user: UserLevel,
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

fn file(root: &Path, p: PathBuf) -> Option<ConfigFile> {
    let m = std::fs::metadata(&p).ok().filter(|m| m.is_file())?;
    Some(ConfigFile {
        path: rel(root, &p),
        bytes: m.len(),
    })
}

/// `description:` (and `name:`) from a Markdown file's YAML front matter.
fn front_matter(p: &Path) -> (Option<String>, Option<String>) {
    let Ok(text) = std::fs::read_to_string(p) else {
        return (None, None);
    };
    let head: String = text.chars().take(MAX_HEAD).collect();
    let mut lines = head.lines();
    if lines.next().map(str::trim) != Some("---") {
        return (None, None);
    }
    let (mut name, mut desc) = (None, None);
    for l in lines {
        if l.trim() == "---" {
            break;
        }
        let clean = |v: &str| {
            let v = v.trim().trim_matches(|c| c == '"' || c == '\'').trim();
            let one: String = v.chars().take(200).collect();
            (!one.is_empty()).then_some(one)
        };
        if let Some(v) = l.strip_prefix("name:") {
            name = clean(v);
        } else if let Some(v) = l.strip_prefix("description:") {
            desc = clean(v);
        }
    }
    (name, desc)
}

fn markdown_items(root: &Path, dir: &Path, nested_names: bool) -> Vec<ConfigItem> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if nested_names {
                    stack.push(p);
                }
            } else if p.extension().is_some_and(|x| x == "md") && out.len() < MAX_ITEMS {
                // Commands in sub-folders are namespaced ("frontend:test").
                let stem = p
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let ns: Vec<String> = p
                    .parent()
                    .and_then(|par| par.strip_prefix(dir).ok())
                    .map(|r| r.iter().map(|c| c.to_string_lossy().into_owned()).collect())
                    .unwrap_or_default();
                let (fm_name, description) = front_matter(&p);
                let name = fm_name.filter(|_| !nested_names).unwrap_or_else(|| {
                    if ns.is_empty() {
                        stem.clone()
                    } else {
                        format!("{}:{stem}", ns.join(":"))
                    }
                });
                out.push(ConfigItem {
                    name,
                    path: rel(root, &p),
                    description,
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn skills(root: &Path, dir: &Path) -> Vec<ConfigItem> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<ConfigItem> = rd
        .flatten()
        .filter_map(|e| {
            let skill = e.path().join("SKILL.md");
            skill.is_file().then(|| {
                let (name, description) = front_matter(&skill);
                ConfigItem {
                    name: name.unwrap_or_else(|| e.file_name().to_string_lossy().into_owned()),
                    path: rel(root, &skill),
                    description,
                }
            })
        })
        .take(MAX_ITEMS)
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn mcp_servers(path: &Path) -> Vec<McpServer> {
    let Some(v) = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    else {
        return Vec::new();
    };
    let Some(servers) = v.get("mcpServers").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out: Vec<McpServer> = servers
        .iter()
        .take(MAX_ITEMS)
        .map(|(name, s)| {
            let transport = match s.get("type").and_then(Value::as_str) {
                Some(t @ ("stdio" | "http" | "sse")) => t.to_string(),
                _ if s.get("command").is_some() => "stdio".into(),
                _ if s.get("url").is_some() => "http".into(),
                _ => "unknown".into(),
            };
            McpServer {
                name: name.chars().take(100).collect(),
                transport,
            }
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn read(project: &Path, user_dir: Option<&Path>) -> ClaudeConfig {
    let dot = project.join(".claude");
    let memory_files = ["CLAUDE.md", "CLAUDE.local.md", ".claude/CLAUDE.md"]
        .iter()
        .filter_map(|f| file(project, project.join(f)))
        .collect();
    let settings_files = [
        ".claude/settings.json",
        ".claude/settings.local.json",
        ".mcp.json",
    ]
    .iter()
    .filter_map(|f| file(project, project.join(f)))
    .collect();
    let user = user_dir
        .map(|u| UserLevel {
            commands: markdown_items(u, &u.join("commands"), true).len(),
            skills: skills(u, &u.join("skills")).len(),
            agents: markdown_items(u, &u.join("agents"), false).len(),
            memory_file: u.join("CLAUDE.md").is_file(),
        })
        .unwrap_or_default();
    ClaudeConfig {
        memory_files,
        commands: markdown_items(project, &dot.join("commands"), true),
        skills: skills(project, &dot.join("skills")),
        agents: markdown_items(project, &dot.join("agents"), false),
        mcp_servers: mcp_servers(&project.join(".mcp.json")),
        settings_files,
        user,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_documented_locations_and_never_mcp_secrets() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        std::fs::write(p.join("CLAUDE.md"), "# Rules").unwrap();
        std::fs::create_dir_all(p.join(".claude/commands/frontend")).unwrap();
        std::fs::write(
            p.join(".claude/commands/review.md"),
            "---\ndescription: Review the diff\n---\nbody",
        )
        .unwrap();
        std::fs::write(p.join(".claude/commands/frontend/test.md"), "run tests").unwrap();
        std::fs::create_dir_all(p.join(".claude/skills/deploy")).unwrap();
        std::fs::write(
            p.join(".claude/skills/deploy/SKILL.md"),
            "---\nname: deploy\ndescription: \"Ship it\"\n---\n",
        )
        .unwrap();
        std::fs::create_dir_all(p.join(".claude/agents")).unwrap();
        std::fs::write(
            p.join(".claude/agents/sec.md"),
            "---\nname: security-reviewer\n---\n",
        )
        .unwrap();
        std::fs::write(
            p.join(".mcp.json"),
            r#"{"mcpServers":{"github":{"command":"npx","env":{"GITHUB_TOKEN":"ghp_secret"}},"docs":{"type":"http","url":"https://x","headers":{"Authorization":"Bearer s"}}}}"#,
        )
        .unwrap();
        let c = read(p, None);
        assert_eq!(c.memory_files.len(), 1);
        assert_eq!(c.memory_files[0].path, "CLAUDE.md");
        let names: Vec<&str> = c.commands.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, vec!["frontend:test", "review"]);
        assert_eq!(
            c.commands[1].description.as_deref(),
            Some("Review the diff")
        );
        assert_eq!(c.commands[1].path, ".claude/commands/review.md");
        assert_eq!(
            (
                c.skills[0].name.as_str(),
                c.skills[0].description.as_deref()
            ),
            ("deploy", Some("Ship it"))
        );
        assert_eq!(c.agents[0].name, "security-reviewer");
        assert_eq!(
            c.mcp_servers,
            vec![
                McpServer {
                    name: "docs".into(),
                    transport: "http".into()
                },
                McpServer {
                    name: "github".into(),
                    transport: "stdio".into()
                },
            ]
        );
        let json = serde_json::to_string(&c).unwrap();
        assert!(!json.contains("ghp_secret") && !json.contains("Bearer"));
        assert_eq!(
            c.settings_files
                .iter()
                .map(|f| f.path.as_str())
                .collect::<Vec<_>>(),
            vec![".mcp.json"]
        );
    }

    #[test]
    fn an_empty_folder_has_no_configuration() {
        let d = tempfile::tempdir().unwrap();
        let c = read(d.path(), None);
        assert!(c.memory_files.is_empty() && c.commands.is_empty() && c.mcp_servers.is_empty());
    }
}
