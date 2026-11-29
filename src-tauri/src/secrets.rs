//! Secret vault (A.8, TD-026).
//!
//! Values are stored only in the OS keychain (Windows Credential Manager, macOS Keychain, Linux
//! Secret Service) through the `keyring` crate; there is no plain-text fallback: if the keychain is
//! unavailable, saving fails. SQLite keeps only the variable name, its scope (one project or all
//! projects) and an optional note. Values are read at launch time and injected into the agent's
//! environment; they are never returned to the UI, never logged and never stored in the database
//! or in event details.

use crate::db::{self, Database};
use crate::error::{AppError, AppResult};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

const SERVICE: &str = "com.yallapps.devcorepilot";

/// Where secret values live. The OS keychain in the app; an in-memory map in tests.
pub trait SecretStore: Send + Sync {
    fn set(&self, key: &str, value: &str) -> AppResult<()>;
    fn get(&self, key: &str) -> AppResult<Option<String>>;
    fn delete(&self, key: &str) -> AppResult<()>;
}

pub struct OsKeychain;

fn kerr(e: keyring::Error) -> AppError {
    AppError::Io(std::io::Error::other(format!("OS keychain: {e}")))
}

impl SecretStore for OsKeychain {
    fn set(&self, key: &str, value: &str) -> AppResult<()> {
        keyring::Entry::new(SERVICE, key)
            .and_then(|e| e.set_password(value))
            .map_err(kerr)
    }
    fn get(&self, key: &str) -> AppResult<Option<String>> {
        match keyring::Entry::new(SERVICE, key).and_then(|e| e.get_password()) {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(kerr(e)),
        }
    }
    fn delete(&self, key: &str) -> AppResult<()> {
        match keyring::Entry::new(SERVICE, key).and_then(|e| e.delete_credential()) {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(kerr(e)),
        }
    }
}

fn store_key(id: &str) -> String {
    format!("secret:{id}")
}

#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SecretInfo {
    pub id: String,
    /// `None` = injected into every project's sessions.
    pub project_id: Option<String>,
    /// Environment variable name.
    pub name: String,
    pub note: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Variables DevCorePilot or the OS rely on: a secret may not replace them.
const RESERVED: &[&str] = &[
    "PATH",
    "PATHEXT",
    "HOME",
    "USERPROFILE",
    "SYSTEMROOT",
    "WINDIR",
    "COMSPEC",
    "SHELL",
    "TERM",
    "APPDATA",
    "LOCALAPPDATA",
    "TEMP",
    "TMP",
    "CODEX_HOME",
    "CLAUDE_CONFIG_DIR",
];

pub fn validate_name(name: &str) -> AppResult<()> {
    let ok_chars = name
        .chars()
        .enumerate()
        .all(|(i, c)| c == '_' || c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit()));
    if name.is_empty() || name.len() > 128 || !ok_chars {
        return Err(AppError::Validation(
            "use an environment variable name: letters, digits and _, not starting with a digit"
                .into(),
        ));
    }
    let upper = name.to_ascii_uppercase();
    if upper.starts_with("DEVCOREPILOT")
        || upper.starts_with("DCP_")
        || RESERVED.contains(&upper.as_str())
    {
        return Err(AppError::Validation(format!(
            "{name} is used by DevCorePilot or the system and cannot be a secret"
        )));
    }
    Ok(())
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<SecretInfo> {
    Ok(SecretInfo {
        id: r.get(0)?,
        project_id: r.get(1)?,
        name: r.get(2)?,
        note: r.get(3)?,
        created_at: r.get(4)?,
        updated_at: r.get(5)?,
    })
}

const COLS: &str = "id, project_id, name, note, created_at, updated_at";

/// All secrets (names and scopes only), global ones first.
pub fn list(c: &Connection) -> AppResult<Vec<SecretInfo>> {
    let mut q = c.prepare(&format!(
        "SELECT {COLS} FROM secrets ORDER BY project_id IS NOT NULL, project_id, name"
    ))?;
    let v = q.query_map([], row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(v)
}

/// Secrets injected into a session of `project_id`: global ones, overridden by the project's own
/// when the name is the same.
pub fn for_project(c: &Connection, project_id: Option<&str>) -> AppResult<Vec<SecretInfo>> {
    let mut out: Vec<SecretInfo> = Vec::new();
    for s in list(c)? {
        let applies = s.project_id.is_none() || s.project_id.as_deref() == project_id;
        if !applies {
            continue;
        }
        if let Some(i) = out.iter().position(|o| o.name == s.name) {
            if s.project_id.is_some() {
                out[i] = s;
            }
        } else {
            out.push(s);
        }
    }
    Ok(out)
}

/// Creates or replaces a secret. The value goes to the keychain first; the row is written only if
/// that succeeded (no metadata without a value).
pub fn save(
    db: &Database,
    store: &dyn SecretStore,
    project_id: Option<&str>,
    name: &str,
    value: &str,
    note: Option<&str>,
) -> AppResult<SecretInfo> {
    validate_name(name)?;
    if value.is_empty() {
        return Err(AppError::Validation("the value is empty".into()));
    }
    if value.len() > 16 * 1024 {
        return Err(AppError::Validation(
            "the value is larger than 16 KB".into(),
        ));
    }
    let existing: Option<String> = db.with(|c| {
        Ok(c.query_row(
            "SELECT id FROM secrets WHERE COALESCE(project_id, '') = COALESCE(?1, '') AND name = ?2",
            params![project_id, name],
            |r| r.get(0),
        )
        .optional()?)
    })?;
    let id = existing.clone().unwrap_or_else(db::new_id);
    store.set(&store_key(&id), value)?;
    let now = db::now();
    let note = note.map(str::trim).filter(|n| !n.is_empty());
    db.with(|c| {
        if existing.is_some() {
            c.execute(
                "UPDATE secrets SET note = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, note, now],
            )?;
        } else {
            c.execute(
                "INSERT INTO secrets (id, project_id, name, note, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![id, project_id, name, note, now],
            )?;
        }
        Ok(c.query_row(&format!("SELECT {COLS} FROM secrets WHERE id = ?1"), [&id], row)?)
    })
}

/// Removes a secret from the keychain, then its row.
pub fn delete(db: &Database, store: &dyn SecretStore, id: &str) -> AppResult<()> {
    store.delete(&store_key(id))?;
    db.with(|c| {
        c.execute("DELETE FROM secrets WHERE id = ?1", [id])?;
        Ok(())
    })
}

/// Removes the keychain entries of a project's secrets (before the project is deleted; the rows
/// go with it through `ON DELETE CASCADE`).
pub fn delete_for_project(
    db: &Database,
    store: &dyn SecretStore,
    project_id: &str,
) -> AppResult<()> {
    let ids: Vec<String> = db.with(|c| {
        let mut q = c.prepare("SELECT id FROM secrets WHERE project_id = ?1")?;
        let v = q
            .query_map([project_id], |r| r.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    })?;
    for id in ids {
        delete(db, store, &id)?;
    }
    Ok(())
}

/// Environment variables for a session: `(name, value)` read from the keychain. A secret whose
/// value cannot be read stops the launch (the error names the variable, never the value).
pub fn environment(
    db: &Database,
    store: &dyn SecretStore,
    project_id: Option<&str>,
) -> AppResult<Vec<(String, String)>> {
    let list = db.with(|c| for_project(c, project_id))?;
    let mut env = Vec::with_capacity(list.len());
    for s in list {
        match store.get(&store_key(&s.id))? {
            Some(v) => env.push((s.name, v)),
            None => {
                return Err(AppError::NotFound(format!(
                    "secret {} is missing from the OS keychain; set it again in Settings › Secrets",
                    s.name
                )));
            }
        }
    }
    Ok(env)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use parking_lot::Mutex;
    use std::collections::HashMap;

    #[derive(Default)]
    pub struct MemoryStore(pub Mutex<HashMap<String, String>>);
    impl SecretStore for MemoryStore {
        fn set(&self, k: &str, v: &str) -> AppResult<()> {
            self.0.lock().insert(k.into(), v.into());
            Ok(())
        }
        fn get(&self, k: &str) -> AppResult<Option<String>> {
            Ok(self.0.lock().get(k).cloned())
        }
        fn delete(&self, k: &str) -> AppResult<()> {
            self.0.lock().remove(k);
            Ok(())
        }
    }

    struct Broken;
    impl SecretStore for Broken {
        fn set(&self, _: &str, _: &str) -> AppResult<()> {
            Err(AppError::Io(std::io::Error::other(
                "OS keychain: unavailable",
            )))
        }
        fn get(&self, _: &str) -> AppResult<Option<String>> {
            Ok(None)
        }
        fn delete(&self, _: &str) -> AppResult<()> {
            Ok(())
        }
    }

    fn db_with_project() -> (tempfile::TempDir, Database, String) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let p = db
            .with(|c| crate::db::repo::project_insert(c, "p", dir.path().to_str().unwrap()))
            .unwrap();
        (dir, db, p.id)
    }

    #[test]
    fn values_stay_in_the_store_and_projects_override_globals() {
        let (_d, db, pid) = db_with_project();
        let store = MemoryStore::default();
        save(
            &db,
            &store,
            None,
            "API_TOKEN",
            "global-value",
            Some("shared"),
        )
        .unwrap();
        save(&db, &store, None, "OTHER", "o", None).unwrap();
        let own = save(&db, &store, Some(&pid), "API_TOKEN", "project-value", None).unwrap();
        // Replacing keeps the id and updates the value.
        let again = save(
            &db,
            &store,
            Some(&pid),
            "API_TOKEN",
            "project-value-2",
            None,
        )
        .unwrap();
        assert_eq!(own.id, again.id);

        let mut env = environment(&db, &store, Some(&pid)).unwrap();
        env.sort();
        assert_eq!(
            env,
            vec![
                ("API_TOKEN".into(), "project-value-2".into()),
                ("OTHER".into(), "o".into())
            ]
        );
        assert_eq!(environment(&db, &store, None).unwrap().len(), 2);

        // Nothing secret in the database file.
        let dump: Vec<String> = db
            .with(|c| {
                let mut q = c.prepare("SELECT name || '|' || COALESCE(note,'') FROM secrets")?;
                let v = q
                    .query_map([], |r| r.get(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(v)
            })
            .unwrap();
        assert!(dump.iter().all(|r| !r.contains("value")), "{dump:?}");

        delete_for_project(&db, &store, &pid).unwrap();
        assert_eq!(
            store.0.lock().len(),
            2,
            "project entry removed from the store"
        );
        assert_eq!(
            environment(&db, &store, Some(&pid)).unwrap(),
            environment(&db, &store, None).unwrap()
        );
    }

    #[test]
    fn missing_keychain_value_stops_the_launch_and_broken_keychain_saves_nothing() {
        let (_d, db, _) = db_with_project();
        let store = MemoryStore::default();
        let s = save(&db, &store, None, "TOKEN", "v", None).unwrap();
        store.0.lock().clear();
        let err = environment(&db, &store, None).unwrap_err().to_string();
        assert!(err.contains("TOKEN") && !err.contains(&s.id));

        assert!(save(&db, &Broken, None, "NEW_ONE", "v", None).is_err());
        assert!(
            db.with(list).unwrap().iter().all(|s| s.name != "NEW_ONE"),
            "no row without a value"
        );
    }

    /// Real OS keychain round trip (run explicitly: `cargo test os_keychain -- --ignored`).
    #[test]
    #[ignore]
    fn os_keychain_round_trip() {
        let k = format!("secret:test-{}", uuid::Uuid::new_v4());
        let os = OsKeychain;
        assert_eq!(os.get(&k).unwrap(), None);
        os.set(&k, "round-trip").unwrap();
        assert_eq!(os.get(&k).unwrap().as_deref(), Some("round-trip"));
        os.set(&k, "replaced").unwrap();
        assert_eq!(os.get(&k).unwrap().as_deref(), Some("replaced"));
        os.delete(&k).unwrap();
        assert_eq!(os.get(&k).unwrap(), None);
        os.delete(&k).unwrap();
    }

    #[test]
    fn names_are_validated() {
        for ok in ["API_KEY", "_X", "a1"] {
            assert!(validate_name(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "1A",
            "A-B",
            "PATH",
            "path",
            "DEVCOREPILOT_HOOK_PORT",
            "DCP_X",
            "A B",
        ] {
            assert!(validate_name(bad).is_err(), "{bad}");
        }
    }
}
