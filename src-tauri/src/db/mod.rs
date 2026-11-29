pub mod migrations;
pub mod repo;

use crate::error::{AppError, AppResult};
use parking_lot::Mutex;
use rusqlite::Connection;
use std::path::{Path, PathBuf};

pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Thread-safe handle to the SQLite database.
pub struct Database {
    conn: Mutex<Connection>,
    path: Option<PathBuf>,
}

impl Database {
    /// Open (or create) the database file, apply pragmas and pending migrations.
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let db = Self {
            conn: Mutex::new(conn),
            path: Some(path.to_path_buf()),
        };
        db.init()?;
        Ok(db)
    }

    /// Read-only access for helper processes (local MCP server): no migration, no backup, no
    /// writes. Fails if the database does not exist yet.
    pub fn open_read_only(path: &Path) -> AppResult<Self> {
        let conn = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(Self {
            conn: Mutex::new(conn),
            path: Some(path.to_path_buf()),
        })
    }

    /// In-memory database (tests).
    pub fn open_in_memory() -> AppResult<Self> {
        let db = Self {
            conn: Mutex::new(Connection::open_in_memory()?),
            path: None,
        };
        db.init()?;
        Ok(db)
    }

    fn init(&self) -> AppResult<()> {
        {
            let c = self.conn.lock();
            c.pragma_update(None, "foreign_keys", "ON")?;
            if self.path.is_some() {
                c.pragma_update(None, "journal_mode", "WAL")?;
                c.pragma_update(None, "synchronous", "NORMAL")?;
            }
            c.busy_timeout(std::time::Duration::from_secs(5))?;
        }
        self.migrate()
    }

    pub fn schema_version(&self) -> AppResult<i64> {
        let c = self.conn.lock();
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL);",
        )?;
        Ok(c.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )?)
    }

    fn migrate(&self) -> AppResult<()> {
        let current = self.schema_version()?;
        let pending: Vec<_> = migrations::MIGRATIONS
            .iter()
            .filter(|(v, _)| *v > current)
            .collect();
        if pending.is_empty() {
            return Ok(());
        }
        if current > 0
            && let Some(path) = &self.path
        {
            let backup = path.with_extension(format!("pre-v{}.bak.db", pending[0].0));
            self.backup_to(&backup)?;
            log::info!(
                "database backup written before migration: {}",
                backup.display()
            );
        }
        let mut c = self.conn.lock();
        for (version, sql) in pending {
            let tx = c.transaction()?;
            tx.execute_batch(sql)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                rusqlite::params![version, now()],
            )?;
            tx.commit()?;
            log::info!("applied migration v{version}");
        }
        Ok(())
    }

    /// Consistent online backup of the whole database.
    pub fn backup_to(&self, target: &Path) -> AppResult<()> {
        if target.exists() {
            return Err(AppError::Conflict(format!(
                "backup target already exists: {}",
                target.display()
            )));
        }
        let c = self.conn.lock();
        c.execute("VACUUM INTO ?1", [target.to_string_lossy()])?;
        Ok(())
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn with<T>(&self, f: impl FnOnce(&Connection) -> AppResult<T>) -> AppResult<T> {
        let c = self.conn.lock();
        f(&c)
    }

    pub fn with_tx<T>(
        &self,
        f: impl FnOnce(&rusqlite::Transaction) -> AppResult<T>,
    ) -> AppResult<T> {
        let mut c = self.conn.lock();
        let tx = c.transaction()?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_apply_and_are_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("t.db");
        let db = Database::open(&p).unwrap();
        let v = db.schema_version().unwrap();
        assert_eq!(v, migrations::MIGRATIONS.last().unwrap().0);
        drop(db);
        let db = Database::open(&p).unwrap();
        assert_eq!(db.schema_version().unwrap(), v);
    }

    #[test]
    fn backup_refuses_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("a.db")).unwrap();
        let b = dir.path().join("b.db");
        db.backup_to(&b).unwrap();
        assert!(b.exists());
        assert!(db.backup_to(&b).is_err());
    }
}
