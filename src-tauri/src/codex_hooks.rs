//! Opt-in installation of DevCorePilot's Codex lifecycle hooks (TD-025).
//!
//! Codex reads user hooks from `$CODEX_HOME/hooks.json` (documented) and runs a non-managed hook
//! only after the user trusted it in Codex (`/hooks`, recorded against the hook's hash). This module
//! only edits that file, and only when the user asks: it adds one command hook per event, all
//! pointing to `devcorepilot hook-relay --codex-hooks`, keeps every other hook untouched, saves a
//! backup first and writes atomically. It never trusts the hooks for the user and never uses
//! `--dangerously-bypass-hook-trust`.
//!
//! The relay forwards a payload only when the Codex process was launched by DevCorePilot (the hook
//! server's port and token are in its environment); for any other Codex session it exits at once
//! without output, so installed hooks are inert outside DevCorePilot.

use crate::error::{AppError, AppResult};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// Argument that marks our hook commands (used to find and remove them).
pub const MARKER: &str = "--codex-hooks";

/// Events DevCorePilot listens to (documented Codex hook events).
/// - `SessionStart`: session id from the first second (no rollout matching needed),
/// - `UserPromptSubmit`: measured Working + the prompt for the activity log,
/// - `PermissionRequest`: measured *Needs input* (DevCorePilot never answers it),
/// - `Stop`: measured Ready and turn-end delivery of queued prompts.
pub const EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "PermissionRequest",
    "Stop",
];

/// Seconds Codex waits for our hook (turn-end delivery waits up to 4 s for the UI).
const TIMEOUT: u64 = 10;

pub fn hooks_file(codex_home: &Path) -> PathBuf {
    codex_home.join("hooks.json")
}

/// The command string written into hooks.json for this executable.
pub fn command_for(exe: &Path) -> String {
    format!("\"{}\" hook-relay {MARKER}", exe.display())
}

fn is_ours(handler: &Value) -> bool {
    handler
        .get("command")
        .and_then(Value::as_str)
        .is_some_and(|c| c.contains("hook-relay") && c.contains(MARKER))
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HooksStatus {
    pub path: String,
    /// Every DevCorePilot event is present.
    pub installed: bool,
    /// Some DevCorePilot hooks exist but point to another executable or miss events
    /// (reinstalling changes their hash: Codex asks to trust them again).
    pub outdated: bool,
    /// Hooks of the user or of other tools in the same file (kept as they are).
    pub other_hooks: usize,
    /// The file exists but is not valid JSON: DevCorePilot refuses to touch it.
    pub unreadable: bool,
}

fn read(path: &Path) -> AppResult<Option<Value>> {
    match std::fs::read_to_string(path) {
        Ok(s) if s.trim().is_empty() => Ok(Some(json!({}))),
        Ok(s) => serde_json::from_str(&s).map(Some).map_err(|e| {
            AppError::Validation(format!("{} is not valid JSON: {e}", path.display()))
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(AppError::Io(e)),
    }
}

pub fn status(codex_home: &Path, exe: &Path) -> HooksStatus {
    let path = hooks_file(codex_home);
    let mut st = HooksStatus {
        path: path.to_string_lossy().into_owned(),
        installed: false,
        outdated: false,
        other_hooks: 0,
        unreadable: false,
    };
    let doc = match read(&path) {
        Ok(Some(d)) => d,
        Ok(None) => return st,
        Err(_) => {
            st.unreadable = true;
            return st;
        }
    };
    let want = command_for(exe);
    let mut current = 0;
    let mut stale = 0;
    if let Some(hooks) = doc.get("hooks").and_then(Value::as_object) {
        for (event, groups) in hooks {
            for handler in groups
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|g| g.get("hooks").and_then(Value::as_array))
                .flatten()
            {
                if !is_ours(handler) {
                    st.other_hooks += 1;
                } else if EVENTS.contains(&event.as_str())
                    && handler.get("command").and_then(Value::as_str) == Some(want.as_str())
                {
                    current += 1;
                } else {
                    stale += 1;
                }
            }
        }
    }
    st.installed = current == EVENTS.len() && stale == 0;
    st.outdated = !st.installed && (current + stale) > 0;
    st
}

/// Removes our handlers from a hooks document, dropping groups and events left empty.
fn strip_ours(doc: &mut Value) {
    let Some(hooks) = doc.get_mut("hooks").and_then(Value::as_object_mut) else {
        return;
    };
    for groups in hooks.values_mut() {
        if let Some(arr) = groups.as_array_mut() {
            for g in arr.iter_mut() {
                if let Some(hs) = g.get_mut("hooks").and_then(Value::as_array_mut) {
                    hs.retain(|h| !is_ours(h));
                }
            }
            arr.retain(|g| {
                g.get("hooks")
                    .and_then(Value::as_array)
                    .is_none_or(|h| !h.is_empty())
            });
        }
    }
    hooks.retain(|_, g| g.as_array().is_none_or(|a| !a.is_empty()));
}

fn write_atomic(path: &Path, doc: &Value) -> AppResult<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.devcorepilot-tmp");
    let text =
        serde_json::to_string_pretty(doc).map_err(|e| AppError::Validation(e.to_string()))?;
    std::fs::write(&tmp, text + "\n")?;
    Ok(std::fs::rename(&tmp, path)?)
}

/// Copy of the current file next to it before any change (`hooks.json.devcorepilot-backup`).
fn backup(path: &Path) -> AppResult<Option<PathBuf>> {
    if !path.exists() {
        return Ok(None);
    }
    let b = path.with_extension("json.devcorepilot-backup");
    std::fs::copy(path, &b)?;
    Ok(Some(b))
}

/// Adds (or refreshes) DevCorePilot's hooks. Returns the backup path, if a file existed.
pub fn install(codex_home: &Path, exe: &Path) -> AppResult<Option<PathBuf>> {
    let path = hooks_file(codex_home);
    let mut doc = read(&path)?.unwrap_or_else(|| json!({}));
    let Some(obj) = doc.as_object_mut() else {
        return Err(AppError::Validation(format!(
            "{} does not contain a JSON object",
            path.display()
        )));
    };
    let saved = backup(&path)?;
    let mut doc_value = Value::Object(std::mem::take(obj));
    strip_ours(&mut doc_value);
    let obj = doc_value.as_object_mut().expect("object");
    let hooks = obj
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(hooks) = hooks.as_object_mut() else {
        return Err(AppError::Validation(
            "\"hooks\" in hooks.json is not an object".into(),
        ));
    };
    let cmd = command_for(exe);
    for event in EVENTS {
        let groups = hooks
            .entry(event.to_string())
            .or_insert_with(|| Value::Array(vec![]));
        let Some(arr) = groups.as_array_mut() else {
            return Err(AppError::Validation(format!(
                "\"hooks.{event}\" in hooks.json is not a list"
            )));
        };
        arr.push(json!({
            "hooks": [{
                "type": "command",
                "command": cmd,
                "timeout": TIMEOUT,
                "statusMessage": "DevCorePilot"
            }]
        }));
    }
    write_atomic(&path, &doc_value)?;
    Ok(saved)
}

/// Removes only DevCorePilot's hooks. Deletes the file if nothing else is left in it.
pub fn uninstall(codex_home: &Path) -> AppResult<()> {
    let path = hooks_file(codex_home);
    let Some(mut doc) = read(&path)? else {
        return Ok(());
    };
    backup(&path)?;
    strip_ours(&mut doc);
    let empty = doc.as_object().is_some_and(|o| {
        o.iter()
            .all(|(k, v)| k == "hooks" && v.as_object().is_some_and(|h| h.is_empty()))
    });
    if empty {
        Ok(std::fs::remove_file(&path)?)
    } else {
        write_atomic(&path, &doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exe() -> PathBuf {
        PathBuf::from(r"C:\Program Files\DevCorePilot\devcorepilot.exe")
    }

    #[test]
    fn install_keeps_user_hooks_and_uninstall_restores_them() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let user = json!({
            "description": "mine",
            "hooks": {
                "Stop": [{ "hooks": [{ "type": "command", "command": "notify-send done" }] }],
                "PreToolUse": [{ "matcher": "^Bash$", "hooks": [{ "type": "command", "command": "audit" }] }]
            }
        });
        std::fs::write(hooks_file(home), user.to_string()).unwrap();
        assert!(!status(home, &exe()).installed);
        assert_eq!(status(home, &exe()).other_hooks, 2);

        let backup = install(home, &exe()).unwrap().expect("backup made");
        assert!(backup.exists());
        let st = status(home, &exe());
        assert!(st.installed && !st.outdated, "{st:?}");
        assert_eq!(st.other_hooks, 2);
        let doc: Value =
            serde_json::from_str(&std::fs::read_to_string(hooks_file(home)).unwrap()).unwrap();
        assert_eq!(doc["description"], "mine");
        assert_eq!(
            doc["hooks"]["Stop"].as_array().unwrap().len(),
            2,
            "user Stop hook kept"
        );
        assert_eq!(
            doc["hooks"]["SessionStart"][0]["hooks"][0]["command"],
            format!("\"{}\" hook-relay --codex-hooks", exe().display())
        );

        // Installing twice does not duplicate.
        install(home, &exe()).unwrap();
        let doc2: Value =
            serde_json::from_str(&std::fs::read_to_string(hooks_file(home)).unwrap()).unwrap();
        assert_eq!(doc2, doc);

        // Another executable path: reported as outdated until reinstalled.
        let moved = PathBuf::from(r"D:\Apps\devcorepilot.exe");
        let st = status(home, &moved);
        assert!(st.outdated && !st.installed);

        uninstall(home).unwrap();
        let back: Value =
            serde_json::from_str(&std::fs::read_to_string(hooks_file(home)).unwrap()).unwrap();
        assert_eq!(back, user, "only DevCorePilot hooks removed");
    }

    #[test]
    fn creates_and_removes_its_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("codex");
        assert_eq!(install(&home, &exe()).unwrap(), None);
        assert!(status(&home, &exe()).installed);
        uninstall(&home).unwrap();
        assert!(!hooks_file(&home).exists());
        uninstall(&home).unwrap();
    }

    #[test]
    fn refuses_to_touch_an_invalid_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(hooks_file(dir.path()), "{ not json").unwrap();
        assert!(status(dir.path(), &exe()).unreadable);
        assert!(install(dir.path(), &exe()).is_err());
        assert_eq!(
            std::fs::read_to_string(hooks_file(dir.path())).unwrap(),
            "{ not json"
        );
    }
}
