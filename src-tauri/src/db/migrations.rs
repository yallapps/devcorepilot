//! Forward-only, versioned SQL migrations.
//!
//! Rules:
//! - Never edit a migration that has shipped; add a new one.
//! - Every migration runs inside a transaction together with its version bump.
//! - A backup (`VACUUM INTO`) is taken before applying pending migrations on an existing database.

pub const MIGRATIONS: &[(i64, &str)] = &[
    (1, V1),
    (2, V2),
    (3, V3),
    (4, V4),
    (5, V5),
    (6, V6),
    (7, V7),
    (8, V8),
    (9, V9),
];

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

/// Organization (Lot A.4): groups and sub-groups, pinning, colors, session templates, scheduled
/// prompts, and a full-text index over sessions fed by triggers from data DevCorePilot already
/// records (names, folders, prompts and agent replies from documented hook events).
const V4: &str = r#"
CREATE TABLE session_groups (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    parent_id   TEXT REFERENCES session_groups(id) ON DELETE CASCADE,
    color       TEXT,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL
);
ALTER TABLE sessions ADD COLUMN group_id TEXT REFERENCES session_groups(id) ON DELETE SET NULL;
ALTER TABLE sessions ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0,1));
ALTER TABLE sessions ADD COLUMN color TEXT;

CREATE TABLE session_templates (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL UNIQUE CHECK (length(name) BETWEEN 1 AND 100),
    provider        TEXT NOT NULL,
    project_id      TEXT REFERENCES projects(id) ON DELETE SET NULL,
    session_name    TEXT,
    initial_prompt  TEXT,
    group_id        TEXT REFERENCES session_groups(id) ON DELETE SET NULL,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);

CREATE TABLE scheduled_prompts (
    id           TEXT PRIMARY KEY,
    session_id   TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    body         TEXT NOT NULL CHECK (length(body) BETWEEN 1 AND 20000),
    next_run_at  TEXT NOT NULL,
    repeat       TEXT NOT NULL CHECK (repeat IN ('once','daily','weekdays')),
    status       TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','sent','missed','cancelled')),
    last_run_at  TEXT,
    last_result  TEXT,
    created_at   TEXT NOT NULL
);
CREATE INDEX idx_scheduled_due ON scheduled_prompts(status, next_run_at);

CREATE VIRTUAL TABLE session_fts USING fts5(
    session_id UNINDEXED, kind UNINDEXED, text, tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER session_fts_ins AFTER INSERT ON sessions BEGIN
    INSERT INTO session_fts (session_id, kind, text) VALUES (NEW.id, 'meta', NEW.name || ' ' || NEW.cwd);
END;
CREATE TRIGGER session_fts_upd AFTER UPDATE OF name, cwd ON sessions BEGIN
    DELETE FROM session_fts WHERE session_id = NEW.id AND kind = 'meta';
    INSERT INTO session_fts (session_id, kind, text) VALUES (NEW.id, 'meta', NEW.name || ' ' || NEW.cwd);
END;
CREATE TRIGGER session_fts_del AFTER DELETE ON sessions BEGIN
    DELETE FROM session_fts WHERE session_id = OLD.id;
END;
CREATE TRIGGER session_fts_event AFTER INSERT ON session_events
WHEN NEW.detail IS NOT NULL AND NEW.kind IN
    ('agent:UserPromptSubmit','agent:Stop','agent:agent-turn-complete','queue_prompt_sent','memory_summary_saved')
BEGIN
    INSERT INTO session_fts (session_id, kind, text) VALUES (NEW.session_id, NEW.kind, NEW.detail);
END;
INSERT INTO session_fts (session_id, kind, text) SELECT id, 'meta', name || ' ' || cwd FROM sessions;
INSERT INTO session_fts (session_id, kind, text)
    SELECT session_id, kind, detail FROM session_events
    WHERE detail IS NOT NULL AND kind IN
        ('agent:UserPromptSubmit','agent:Stop','agent:agent-turn-complete','queue_prompt_sent','memory_summary_saved');
"#;

/// Turn-end delivery (TD-023): queued prompts that may be delivered through the Claude Stop hook.
const V5: &str = r#"
ALTER TABLE prompt_queue_items ADD COLUMN auto_deliver INTEGER NOT NULL DEFAULT 0 CHECK (auto_deliver IN (0,1));
"#;

/// Base branch a DevCorePilot worktree was created from (proposed merge target, TD-024).
const V6: &str = r#"
ALTER TABLE git_worktrees ADD COLUMN base_branch TEXT;
"#;

/// Secret vault (A.8, TD-026): names and scope only. Values live in the OS keychain, never here.
const V7: &str = r#"
CREATE TABLE secrets (
    id          TEXT PRIMARY KEY,
    project_id  TEXT REFERENCES projects(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    note        TEXT,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);
CREATE UNIQUE INDEX idx_secrets_scope_name ON secrets(COALESCE(project_id, ''), name);
"#;

/// Plain shell terminals (B.5): which shell a `shell` session runs.
const V8: &str = r#"
ALTER TABLE sessions ADD COLUMN shell TEXT;
"#;

/// Claude Code options chosen per session and per template (model, effort, permission mode,
/// extra folders), as JSON.
const V9: &str = r#"
ALTER TABLE sessions ADD COLUMN launch_options TEXT;
ALTER TABLE session_templates ADD COLUMN launch_options TEXT;
"#;
