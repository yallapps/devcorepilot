use super::*;
use crate::db::repo::NewSession;
use serde_json::json;

fn db() -> Database {
    Database::open_in_memory().unwrap()
}

fn session(db: &Database, project: Option<&str>, cwd: &str, psid: Option<&str>) -> SessionRecord {
    let id = uuid::Uuid::new_v4().to_string();
    db.with(|c| {
        repo::session_insert(
            c,
            &NewSession {
                id: &id,
                project_id: project,
                provider: "claude-code",
                name: "work",
                cwd,
                provider_session_id: psid,
                worktree_path: None,
            },
        )?;
        repo::session_get(c, &id)
    })
    .unwrap()
}

fn draft(title: &str) -> MemoryDraft {
    parse_draft(&json!({
        "title": title,
        "summary": "Refactored the auth module; next: add tests.",
        "items": [
            { "kind": "decision", "text": "Use argon2 for password hashing", "done": false },
            { "kind": "task", "text": "Write integration tests", "done": false },
            { "kind": "task", "text": "Remove old login page", "done": true },
            { "kind": "correction", "text": "La configuration se trouve dans réglages.toml", "done": false }
        ]
    }))
    .unwrap()
}

#[test]
fn drafts_are_validated_and_bounded() {
    assert!(parse_draft(&json!({ "title": "", "summary": "x", "items": [] })).is_err());
    assert!(parse_draft(&json!({ "summary": "x" })).is_err());
    let long = "x".repeat(5000);
    let d = parse_draft(&json!({
        "title": long, "summary": long,
        "items": [
            { "kind": "secret", "text": "dropped: unknown kind" },
            { "kind": "task", "text": "   " },
            { "kind": "task", "text": "kept" },
            { "kind": "decision", "text": "a decision is never done", "done": true }
        ]
    }))
    .unwrap();
    assert_eq!(d.title.chars().count(), 120);
    assert_eq!(d.summary.chars().count(), 2000);
    assert_eq!(d.items.len(), 2);
    assert_eq!(d.items[0].text, "kept");
    assert!(!d.items[1].done, "only tasks can be done");
    let many: Vec<Value> = (0..50)
        .map(|i| json!({ "kind": "task", "text": format!("t{i}") }))
        .collect();
    assert_eq!(
        parse_draft(&json!({ "title": "t", "summary": "s", "items": many }))
            .unwrap()
            .items
            .len(),
        MAX_ITEMS
    );
}

#[test]
fn extracts_summary_from_cli_outputs() {
    let obj = json!({ "title": "T", "summary": "S", "items": [] });
    let claude_structured =
        json!({ "type": "result", "result": "", "structured_output": obj }).to_string();
    assert_eq!(
        extract_summary_json(&claude_structured).unwrap()["title"],
        "T"
    );
    let claude_text =
        json!({ "type": "result", "result": format!("```json\n{obj}\n```") }).to_string();
    assert_eq!(extract_summary_json(&claude_text).unwrap()["summary"], "S");
    let codex = format!("some log line\n{obj}\n");
    assert_eq!(extract_summary_json(&codex).unwrap()["title"], "T");
    assert!(extract_summary_json("not json").is_none());
    assert!(extract_summary_json(r#"{"type":"result","result":"no json here"}"#).is_none());
}

#[test]
fn summary_commands_use_documented_safe_options_only() {
    let schema = std::path::PathBuf::from("schema.json");
    let a = summary_args(ProviderId::ClaudeCode, "abc", Some("haiku"), &schema);
    for flag in [
        "-p",
        "--fork-session",
        "--no-session-persistence",
        "--strict-mcp-config",
        "--json-schema",
    ] {
        assert!(a.iter().any(|x| x == flag), "{flag}");
    }
    let tools = a.iter().position(|x| x == "--tools").unwrap();
    assert_eq!(a[tools + 1], "", "no tools at all");
    assert!(a.windows(2).any(|w| w[0] == "--model" && w[1] == "haiku"));
    assert!(a.windows(2).any(|w| w[0] == "--resume" && w[1] == "abc"));
    assert_eq!(a.last().unwrap(), SUMMARY_PROMPT);
    let c = summary_args(ProviderId::Codex, "t-1", None, &schema);
    assert_eq!(
        &c[..4],
        &["exec", "fork", "--ephemeral", "--skip-git-repo-check"]
    );
    assert!(c.iter().any(|x| x == "sandbox_mode=\"read-only\""));
    assert!(!c.iter().any(|x| x == "-m"));
    for all in [&a, &c] {
        assert!(
            !all.iter()
                .any(|x| x.contains("dangerously") || x.contains("bypass"))
        );
        // Accepted through a .cmd launcher too (cmd.exe fallback).
        assert!(crate::providers::detect::check_cmd_internal(all).is_ok());
    }
}

#[test]
fn storage_search_edit_delete_and_context() {
    let db = db();
    let dir = std::env::temp_dir().to_string_lossy().into_owned();
    let p = db.with(|c| repo::project_insert(c, "Auth", &dir)).unwrap();
    let s = session(&db, Some(&p.id), &dir, Some("psid-1"));
    db.with(|c| {
        let m1 = upsert_for_session(c, &s, &draft("Auth refactor"), Some("haiku"))?;
        // Re-summarizing a session replaces its memory.
        let m2 = upsert_for_session(c, &s, &draft("Auth refactor v2"), Some("haiku"))?;
        assert_eq!(m1.id, m2.id);
        assert_eq!(list(c, &MemoryFilter::default())?.len(), 1);
        assert_eq!(m2.project_name.as_deref(), Some("Auth"));
        assert_eq!(m2.session_name.as_deref(), Some("work"));

        // Accent-insensitive prefix search over title, summary and items.
        let hit = |q: &str| {
            list(
                c,
                &MemoryFilter {
                    query: Some(q.into()),
                    ..Default::default()
                },
            )
            .map(|v| v.len())
        };
        assert_eq!(hit("reglages")?, 1);
        assert_eq!(hit("argon")?, 1);
        assert_eq!(hit("auth refac")?, 1);
        assert_eq!(hit("kubernetes")?, 0);
        assert_eq!(
            hit("\"; DROP TABLE ai_memories; --")?,
            0,
            "FTS syntax is neutralized"
        );

        // A user note, pinned, comes first in the context offered to the next session.
        let note = create_note(
            c,
            NoteInput {
                project_id: Some(p.id.clone()),
                cwd: None,
                title: "Always run cargo fmt".into(),
                summary: "Formatting is checked in CI.".into(),
                items: vec![],
                pinned: true,
            },
        )?;
        let (ctx, n) = context_for(c, Some(&p.id), &dir)?.unwrap();
        assert_eq!(n, 2);
        assert!(ctx.find("Always run cargo fmt").unwrap() < ctx.find("Auth refactor v2").unwrap());
        assert!(ctx.contains("decision: Use argon2"));
        assert!(
            !ctx.contains("Remove old login page"),
            "completed tasks are not offered"
        );
        assert!(ctx.chars().count() <= CONTEXT_MAX_CHARS);
        assert!(context_for(c, None, "C:/elsewhere")?.is_none());

        let edited = update(
            c,
            &note.id,
            MemoryPatch {
                summary: Some("Use cargo fmt --all.".into()),
                pinned: Some(false),
                ..Default::default()
            },
        )?;
        assert!(!edited.pinned);
        assert_eq!(hit("fmt")?, 1);
        assert!(
            update(
                c,
                &note.id,
                MemoryPatch {
                    title: Some(" ".into()),
                    ..Default::default()
                }
            )
            .is_err()
        );

        delete(c, &m2.id)?;
        assert_eq!(hit("argon")?, 0, "deleted memories leave the index");
        assert!(markdown(&edited).contains("# Always run cargo fmt"));
        Ok(())
    })
    .unwrap();
}

#[test]
fn context_is_bounded() {
    let db = db();
    let dir = std::env::temp_dir().to_string_lossy().into_owned();
    let sessions: Vec<_> = (0..8)
        .map(|_| session(&db, None, &dir, Some("p")))
        .collect();
    db.with(|c| {
        for (i, s) in sessions.iter().enumerate() {
            let long = format!("{i} {}", "word ".repeat(380));
            upsert_for_session(
                c,
                s,
                &parse_draft(&json!({ "title": format!("m{i}"), "summary": long, "items": [] }))?,
                None,
            )?;
        }
        let (ctx, n) = context_for(c, None, &dir)?.unwrap();
        assert!(
            ctx.chars().count() <= CONTEXT_MAX_CHARS,
            "{}",
            ctx.chars().count()
        );
        assert!((1..8).contains(&n));
        Ok(())
    })
    .unwrap();
}

#[test]
fn consent_gates_generation_and_candidates_need_a_turn() {
    let db = db();
    let dir = std::env::temp_dir().to_string_lossy().into_owned();
    let s = session(&db, None, &dir, Some("psid"));
    let err = summarize_session(&db, Path::new(&dir), &s.id).unwrap_err();
    assert!(err.to_string().contains("AI memory is off"));
    db.with(|c| repo::setting_set(c, "memory.ai.enabled", &json!(true)))
        .unwrap();
    assert!(
        !ai_enabled(&db),
        "enabling without recorded consent is not enough"
    );
    db.with(|c| repo::setting_set(c, "memory.ai.consentAt", &json!("2026-11-28T00:00:00Z")))
        .unwrap();
    assert!(ai_enabled(&db) && auto_enabled(&db) && inject_enabled(&db) && mcp_enabled(&db));

    db.with(|c| {
        repo::session_mark_ended(c, &s.id, Some(0), "stopped")?;
        assert!(
            backfill_candidates(c, None, 10)?.is_empty(),
            "no turn, nothing to summarize"
        );
        assert!(!had_turn(c, &s.id)?);
        repo::event_insert(c, &s.id, "agent:Stop", Some("done"))?;
        assert_eq!(backfill_candidates(c, None, 10)?, vec![s.id.clone()]);
        Ok(())
    })
    .unwrap();
    let rec = db.with(|c| repo::session_get(c, &s.id)).unwrap();
    assert!(should_auto_summarize(&db, &rec));
    db.with(|c| repo::setting_set(c, "memory.ai.auto", &json!(false)))
        .unwrap();
    assert!(!should_auto_summarize(&db, &rec));
}
