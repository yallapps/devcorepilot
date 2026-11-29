//! Forward-only, versioned SQL migrations.
//!
//! Rules:
//! - Never edit a migration that has shipped; add a new one.
//! - Every migration runs inside a transaction together with its version bump.
//! - A backup (`VACUUM INTO`) is taken before applying pending migrations on an existing database.

pub const MIGRATIONS: &[(i64, &str)] = &[(1, V1), (2, V2), (3, V3)];

const V1: &str = r#"
CREATE TABLE projects (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    path            TEXT NOT NULL UNIQUE,
    instructions    TEXT NOT NULL DEFAULT '',
    color           TEXT,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    last_opened_at  TEXT
);

CREATE TABLE provider_configs (
    provider        TEXT PRIMARY KEY,
    custom_path     TEXT,
    extra_args      TEXT NOT NULL DEFAULT '[]',
    enabled         INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
    updated_at      TEXT NOT NULL
);

CREATE TABLE sessions (
    id                   TEXT PRIMARY KEY,
    project_id           TEXT REFERENCES projects(id) ON DELETE SET NULL,
    provider             TEXT NOT NULL,
    name                 TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    cwd                  TEXT NOT NULL,
    provider_session_id  TEXT,
    status               TEXT NOT NULL CHECK (status IN ('starting','working','waiting_for_input','ready','stopped','failed','unknown')),
    status_confidence    TEXT NOT NULL DEFAULT 'estimated' CHECK (status_confidence IN ('measured','estimated')),
    pid                  INTEGER,
    exit_code            INTEGER,
    last_message         TEXT,
    worktree_path        TEXT,
    archived             INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0,1)),
    created_at           TEXT NOT NULL,
    started_at           TEXT,
    ended_at             TEXT,
    last_activity_at     TEXT
);
CREATE INDEX idx_sessions_project ON sessions(project_id);
CREATE INDEX idx_sessions_provider_status ON sessions(provider, status);
CREATE INDEX idx_sessions_activity ON sessions(last_activity_at DESC);

CREATE TABLE session_events (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL,
    detail      TEXT,
    created_at  TEXT NOT NULL
);
CREATE INDEX idx_session_events_session ON session_events(session_id, created_at);

CREATE TABLE settings (
    key         TEXT PRIMARY KEY,
    value       TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE prompt_templates (
    id          TEXT PRIMARY KEY,
    title       TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    body        TEXT NOT NULL,
    category    TEXT NOT NULL DEFAULT 'General',
    favorite    INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0,1)),
    project_id  TEXT REFERENCES projects(id) ON DELETE CASCADE,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);
CREATE TABLE prompt_template_tags (
    template_id TEXT NOT NULL REFERENCES prompt_templates(id) ON DELETE CASCADE,
    tag         TEXT NOT NULL,
    PRIMARY KEY (template_id, tag)
);

CREATE TABLE prompt_queue_items (
    id          TEXT PRIMARY KEY,
    session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    body        TEXT NOT NULL,
    position    INTEGER NOT NULL,
    status      TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','sent','cancelled')),
    created_at  TEXT NOT NULL,
    sent_at     TEXT
);
CREATE INDEX idx_queue_session ON prompt_queue_items(session_id, status, position);

CREATE TABLE project_memory (
    id          TEXT PRIMARY KEY,
    project_id  TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CHECK (kind IN ('architecture','convention','decision','dependency','issue','instruction')),
    title       TEXT NOT NULL,
    body        TEXT NOT NULL,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);
CREATE INDEX idx_memory_project ON project_memory(project_id, kind);

CREATE TABLE git_worktrees (
    id              TEXT PRIMARY KEY,
    project_id      TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    path            TEXT NOT NULL UNIQUE,
    branch          TEXT NOT NULL,
    created_at      TEXT NOT NULL
);

CREATE TABLE usage_records (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id  TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    provider    TEXT NOT NULL,
    metric      TEXT NOT NULL,
    value       REAL NOT NULL,
    unit        TEXT NOT NULL,
    source      TEXT NOT NULL CHECK (source IN ('measured','estimated')),
    recorded_at TEXT NOT NULL
);
CREATE INDEX idx_usage_provider_time ON usage_records(provider, recorded_at);
"#;

/// Usage samples from documented provider sources (Claude Code status line JSON). Replaces the
/// generic `usage_records` table of V1, which was never written to.
const V2: &str = r#"
DROP TABLE IF EXISTS usage_records;
CREATE TABLE usage_samples (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id           TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    provider             TEXT NOT NULL,
    source               TEXT NOT NULL,
    created_at           TEXT NOT NULL,
    model                TEXT,
    cost_usd             REAL,
    ctx_used_pct         REAL,
    five_hour_pct        REAL,
    five_hour_resets_at  INTEGER,
    seven_day_pct        REAL,
    seven_day_resets_at  INTEGER,
    payload              TEXT NOT NULL
);
CREATE INDEX idx_usage_session ON usage_samples(session_id, id);
CREATE INDEX idx_usage_created ON usage_samples(created_at);
"#;

/// AI memory between sessions (Lot A.2, opt-in): one structured summary per session, editable,
/// plus a full-text index (FTS5, accent-insensitive) shared by the UI and the local MCP server.
const V3: &str = r#"
CREATE TABLE ai_memories (
    id          TEXT PRIMARY KEY,
    session_id  TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    project_id  TEXT REFERENCES projects(id) ON DELETE SET NULL,
    cwd         TEXT NOT NULL,
    provider    TEXT,
    title       TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 300),
    summary     TEXT NOT NULL,
    items       TEXT NOT NULL DEFAULT '[]',
    model       TEXT,
    source      TEXT NOT NULL CHECK (source IN ('ai','user')),
    pinned      INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0,1)),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);
CREATE UNIQUE INDEX idx_ai_memories_session ON ai_memories(session_id) WHERE session_id IS NOT NULL;
CREATE INDEX idx_ai_memories_project ON ai_memories(project_id, updated_at DESC);
CREATE INDEX idx_ai_memories_cwd ON ai_memories(cwd, updated_at DESC);
CREATE VIRTUAL TABLE ai_memories_fts USING fts5(
    memory_id UNINDEXED, title, body, tokenize = 'unicode61 remove_diacritics 2'
);
"#;
