use super::*;
use crate::db::Database;
use crate::db::repo::NewSession;

fn db_with_session(name: &str) -> (Database, String) {
    let db = Database::open_in_memory().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    db.with(|c| {
        repo::session_insert(
            c,
            &NewSession {
                id: &id,
                project_id: None,
                provider: "claude-code",
                name,
                cwd: "C:/work/payments",
                provider_session_id: Some("p-1"),
                worktree_path: None,
            },
        )
        .map(|_| ())
    })
    .unwrap();
    (db, id)
}

#[test]
fn groups_nest_without_cycles_and_deleting_keeps_sessions() {
    let (db, sid) = db_with_session("s");
    db.with(|c| {
        let a = group_create(c, "Clients", None, Some("blue".into()))?;
        let b = group_create(c, "Acme", Some(&a.id), None)?;
        assert!(
            group_create(c, "x", None, Some("chartreuse".into())).is_err(),
            "colors are validated"
        );
        assert!(group_create(c, "  ", None, None).is_err());
        // a cannot move inside its own child.
        let err = group_update(
            c,
            &a.id,
            GroupPatch {
                parent_id: Some(Some(b.id.clone())),
                ..Default::default()
            },
        );
        assert!(err.is_err());
        let moved = group_update(
            c,
            &b.id,
            GroupPatch {
                parent_id: Some(None),
                name: Some("Acme Inc".into()),
                ..Default::default()
            },
        )?;
        assert_eq!((moved.parent_id, moved.name.as_str()), (None, "Acme Inc"));
        let s = session_set_group(c, &sid, Some(&a.id))?;
        assert_eq!(s.group_id.as_deref(), Some(a.id.as_str()));
        group_delete(c, &a.id)?;
        let s = repo::session_get(c, &sid)?;
        assert_eq!(
            s.group_id, None,
            "sessions of a deleted group become ungrouped"
        );
        assert_eq!(group_list(c)?.len(), 1);
        Ok(())
    })
    .unwrap();
}

#[test]
fn pin_color_and_templates() {
    let (db, sid) = db_with_session("s");
    db.with(|c| {
        assert!(session_set_pinned(c, &sid, true)?.pinned);
        assert_eq!(
            session_set_color(c, &sid, Some("teal".into()))?
                .color
                .as_deref(),
            Some("teal")
        );
        assert!(session_set_color(c, &sid, Some("nope".into())).is_err());
        assert_eq!(session_set_color(c, &sid, None)?.color, None);

        let t = SessionTemplate {
            id: String::new(),
            name: "Bug triage".into(),
            provider: "claude-code".into(),
            project_id: None,
            session_name: Some("Triage".into()),
            initial_prompt: Some("Look at the failing tests".into()),
            group_id: None,
            launch: Some(crate::providers::LaunchOptions {
                model: Some(" opus ".into()),
                effort: Some("high".into()),
                permission_mode: Some("plan".into()),
                add_dirs: vec![],
            }),
        };
        let saved = template_save(c, t.clone())?;
        // Same name replaces instead of duplicating.
        let again = template_save(
            c,
            SessionTemplate {
                initial_prompt: Some("v2".into()),
                ..t.clone()
            },
        )?;
        assert_eq!(saved.id, again.id);
        assert_eq!(template_list(c)?.len(), 1);
        assert_eq!(template_list(c)?[0].initial_prompt.as_deref(), Some("v2"));
        // Launch options are kept, trimmed.
        let l = template_list(c)?[0].launch.clone().unwrap();
        assert_eq!(
            (l.model.as_deref(), l.permission_mode.as_deref()),
            (Some("opus"), Some("plan"))
        );
        // A mode where Claude would not ask is refused.
        let mut bad = t.clone();
        bad.launch = Some(crate::providers::LaunchOptions {
            permission_mode: Some("bypassPermissions".into()),
            ..Default::default()
        });
        assert!(template_save(c, bad).is_err());
        assert!(
            template_save(
                c,
                SessionTemplate {
                    provider: "gpt".into(),
                    ..t
                }
            )
            .is_err()
        );
        template_delete(c, &saved.id)?;
        assert!(template_list(c)?.is_empty());
        Ok(())
    })
    .unwrap();
}

#[test]
fn scheduled_prompts_validate_repeat_and_record() {
    let (db, sid) = db_with_session("s");
    let now = Utc::now();
    db.with(|c| {
        let soon = (now + CDuration::minutes(5)).to_rfc3339();
        assert!(schedule_create(c, &sid, "x", &soon, "hourly", now).is_err());
        assert!(schedule_create(c, &sid, " ", &soon, "once", now).is_err());
        assert!(
            schedule_create(
                c,
                &sid,
                "x",
                &(now - CDuration::hours(1)).to_rfc3339(),
                "once",
                now
            )
            .is_err()
        );
        let once = schedule_create(c, &sid, "Run the nightly checks", &soon, "once", now)?;
        let daily = schedule_create(c, &sid, "Standup summary", &soon, "daily", now)?;
        assert!(schedule_due(c, now)?.is_empty());
        let later = now + CDuration::minutes(10);
        assert_eq!(schedule_due(c, later)?.len(), 2);

        schedule_record(c, &once, true, "sent", later)?;
        schedule_record(c, &daily, false, "missed: session not running", later)?;
        let all = schedule_list(c, Some(&sid))?;
        let o = all.iter().find(|p| p.id == once.id).unwrap();
        assert_eq!(o.status, "sent");
        let d = all.iter().find(|p| p.id == daily.id).unwrap();
        assert_eq!(d.status, "pending", "repeating prompts stay scheduled");
        assert!(d.next_run_at > later.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
        schedule_cancel(c, &daily.id)?;
        assert!(schedule_due(c, later + CDuration::days(3))?.is_empty());
        Ok(())
    })
    .unwrap();
    let sat = DateTime::parse_from_rfc3339("2026-11-27T09:00:00Z")
        .unwrap()
        .with_timezone(&Utc); // Friday
    let next = next_occurrence(sat, "weekdays")
        .unwrap()
        .with_timezone(&Local);
    assert!(!matches!(next.weekday(), Weekday::Sat | Weekday::Sun));
    assert!(next_occurrence(sat, "once").is_none());
}

#[test]
fn search_covers_names_prompts_replies_and_memory_and_export_uses_the_log() {
    let (db, sid) = db_with_session("Payments retry");
    db.with(|c| {
        repo::event_insert(c, &sid, "agent:UserPromptSubmit", Some("Ajoute une stratégie de réessai exponentielle"))?;
        repo::event_insert(c, &sid, "agent:Stop", Some("Added exponential backoff to the webhook client"))?;
        repo::event_insert(c, &sid, "agent:PostToolUse", Some("not indexed"))?;
        let s = repo::session_get(c, &sid)?;
        let d = crate::memory::parse_draft(&serde_json::json!({ "title": "Webhook retries", "summary": "Backoff with jitter", "items": [] }))?;
        crate::memory::upsert_for_session(c, &s, &d, None)?;

        let hits = |q: &str| search(c, q, 20);
        let h = hits("strategie reessai")?;
        assert_eq!(h.len(), 1, "accent-insensitive prompt search");
        assert_eq!(h[0].kind, "session");
        assert!(h[0].snippet.contains('['));
        assert_eq!(hits("backoff")?.iter().map(|x| x.kind).collect::<Vec<_>>(), vec!["session", "memory"]);
        assert_eq!(hits("payments")?.len(), 1, "name and folder are indexed");
        assert!(hits("indexed")?.is_empty(), "tool events are not indexed");
        repo::session_rename(c, &sid, "Billing")?;
        assert_eq!(hits("billing")?.len(), 1, "renames are reindexed");
        assert!(hits("")?.is_empty());

        let md = session_markdown(c, &sid)?;
        assert!(md.starts_with("# Billing"));
        assert!(md.contains("### You"));
        assert!(md.contains("Added exponential backoff"));
        assert!(md.contains("Webhook retries"));
        assert!(!md.contains("not indexed"));
        repo::session_delete(c, &sid)?;
        assert!(hits("backoff")?.iter().all(|x| x.kind == "memory"), "deleted sessions leave the index");
        Ok(())
    })
    .unwrap();
}

#[test]
fn editor_open_validates_folder_and_editor() {
    assert!(open_in_editor("vscode", "relative/path").is_err());
    assert!(open_in_editor("notepad-plus-plus", &std::env::temp_dir().to_string_lossy()).is_err());
}
