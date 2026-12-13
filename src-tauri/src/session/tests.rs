//! Integration tests: real processes in real PTYs. The "provider" executable is replaced by a
//! shell through the documented custom-path setting, so no agent CLI is required in CI.

use super::*;
use crate::db::repo::ProviderConfig;
use std::sync::mpsc;
use std::time::Instant;

#[derive(Default)]
struct TestSink {
    notes: Mutex<Vec<(NotificationKind, String)>>,
    updates: Mutex<Vec<String>>,
}
impl SessionSink for TestSink {
    fn session_updated(&self, rec: &SessionRecord) {
        self.updates.lock().push(rec.status.clone());
    }
    fn notify(&self, kind: NotificationKind, _t: &str, body: &str) {
        self.notes.lock().push((kind, body.to_string()));
    }
}

fn shell(script: &str) -> (String, Vec<String>) {
    if cfg!(windows) {
        let comspec =
            std::env::var("ComSpec").unwrap_or_else(|_| "C:\\Windows\\System32\\cmd.exe".into());
        (comspec, vec!["/d".into(), "/c".into(), script.into()])
    } else {
        ("/bin/sh".into(), vec!["-c".into(), script.into()])
    }
}

fn setup(script: &str) -> (Arc<SessionManager>, Arc<TestSink>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let (exe, args) = shell(script);
    db.with(|c| {
        repo::provider_config_set(
            c,
            &ProviderConfig {
                provider: "codex".into(),
                custom_path: Some(crate::providers::test_agent(&exe, &args).0),
                extra_args: crate::providers::test_agent(&exe, &args).1,
                enabled: true,
            },
        )
    })
    .unwrap();
    let sink = Arc::new(TestSink::default());
    let mgr = SessionManager::in_process(db, sink.clone(), dir.path().to_path_buf(), None);
    (mgr, sink, dir)
}

fn req(dir: &Path) -> CreateSessionRequest {
    CreateSessionRequest {
        provider: "codex".into(),
        project_id: None,
        cwd: Some(dir.to_string_lossy().into_owned()),
        name: Some("test".into()),
        worktree_path: None,
        initial_prompt: None,
        cols: Some(100),
        rows: Some(30),
        include_memory: None,
        shell: None,
        launch: None,
    }
}

fn wait_until(mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn runs_real_process_streams_output_and_records_exit() {
    let (mgr, sink, dir) = setup("echo devcorepilot-ok");
    let rec = mgr.create(req(dir.path())).unwrap();
    assert_eq!(rec.provider, "codex");
    // No view attached: the manager itself must answer the ConPTY start-up handshake.
    assert!(
        wait_until(|| !mgr.is_running(&rec.id)),
        "process should exit without a view attached"
    );
    let final_rec = mgr.db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_eq!(final_rec.status, "stopped");
    assert_eq!(final_rec.exit_code, Some(0));
    assert!(final_rec.pid.is_none());
    assert!(
        sink.notes
            .lock()
            .iter()
            .any(|(k, _)| *k == NotificationKind::SessionFinished)
    );
    assert!(
        mgr.attach(&rec.id, Box::new(|_| {})).is_err(),
        "ended sessions cannot be attached"
    );
}

#[test]
fn attached_view_receives_scrollback_then_live_output() {
    let script = if cfg!(windows) {
        "echo first-line & ping -n 3 127.0.0.1 >NUL & echo second-line"
    } else {
        "echo first-line; sleep 1; echo second-line"
    };
    let (mgr, _sink, dir) = setup(script);
    let rec = mgr.create(req(dir.path())).unwrap();
    std::thread::sleep(Duration::from_millis(600));
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let tx = Mutex::new(tx);
    let writer_mgr = mgr.clone();
    let id = rec.id.clone();
    // Behave like a real terminal: answer cursor position requests.
    mgr.attach(
        &rec.id,
        Box::new(move |b| {
            if b.windows(4).any(|w| w == b"\x1b[6n") {
                let _ = writer_mgr.write(&id, b"\x1b[1;1R");
            }
            let _ = tx.lock().send(b.to_vec());
        }),
    )
    .unwrap();
    assert!(wait_until(|| !mgr.is_running(&rec.id)));
    let mut out = Vec::new();
    while let Ok(chunk) = rx.try_recv() {
        out.extend(chunk);
    }
    let text = String::from_utf8_lossy(&out);
    assert!(text.contains("first-line"), "scrollback replayed: {text:?}");
    assert!(
        text.contains("second-line"),
        "live output streamed: {text:?}"
    );
}

#[test]
fn non_zero_exit_is_failed_and_notified() {
    let (mgr, sink, dir) = setup("exit 3");
    let rec = mgr.create(req(dir.path())).unwrap();
    assert!(wait_until(|| !mgr.is_running(&rec.id)));
    let r = mgr.db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_eq!(r.status, "failed");
    assert_eq!(r.exit_code, Some(3));
    assert!(
        sink.notes
            .lock()
            .iter()
            .any(|(k, _)| *k == NotificationKind::SessionFailed)
    );
}

#[test]
fn hook_signal_sets_measured_ready_and_stop_is_not_failure() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, sink, dir) = setup(long);
    let rec = mgr.create(req(dir.path())).unwrap();
    assert!(mgr.is_running(&rec.id));
    // Prompt submission is refused while state is not measured-ready.
    assert!(mgr.submit_prompt(&rec.id, "hello").is_err());
    // A turn-complete from an auxiliary thread (no rollout, unknown id) is ignored.
    mgr.handle_hook(HookMessage {
        token: String::new(),
        session: rec.id.clone(),
        provider: "codex".into(),
        want_reply: false,
        payload: serde_json::json!({"type":"agent-turn-complete","thread-id":"title-thread","last-assistant-message":"{\"title\":\"x\"}"}),
    });
    let r = mgr.db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_ne!(r.status, "ready");
    assert_eq!(r.provider_session_id, None);
    // Once the main thread id is known, its turn completion is accepted.
    mgr.db
        .with(|c| repo::session_set_provider_id(c, &rec.id, "thread-42"))
        .unwrap();
    mgr.handle_hook(HookMessage {
        token: String::new(),
        session: rec.id.clone(),
        provider: "codex".into(),
        want_reply: false,
        payload: serde_json::json!({"type":"agent-turn-complete","thread-id":"thread-42","last-assistant-message":"All done"}),
    });
    let r = mgr.db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_eq!(r.status, "ready");
    assert_eq!(r.status_confidence, "measured");
    assert_eq!(r.provider_session_id.as_deref(), Some("thread-42"));
    assert_eq!(r.last_message.as_deref(), Some("All done"));
    assert!(
        sink.notes
            .lock()
            .iter()
            .any(|(k, _)| *k == NotificationKind::TurnComplete)
    );

    mgr.stop(&rec.id).unwrap();
    assert!(wait_until(|| !mgr.is_running(&rec.id)));
    let r = mgr.db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_eq!(r.status, "stopped", "user stop is not a failure");

    // The session is resumable now that the provider id is known; a duplicate resume is refused.
    let resumed = mgr.resume(&rec.id, None, None).unwrap();
    assert!(mgr.is_running(&resumed.id));
    assert!(mgr.resume(&rec.id, None, None).is_err());
    mgr.stop_all();
    assert!(wait_until(|| !mgr.is_running(&rec.id)));
}

#[test]
fn reconcile_marks_dead_sessions_stopped() {
    let (mgr, _sink, dir) = setup("exit 0");
    let id = uuid::Uuid::new_v4().to_string();
    mgr.db
        .with(|c| {
            repo::session_insert(
                c,
                &NewSession {
                    id: &id,
                    project_id: None,
                    provider: "codex",
                    name: "x",
                    cwd: &dir.path().to_string_lossy(),
                    provider_session_id: None,
                    worktree_path: None,
                },
            )?;
            repo::session_mark_started(c, &id, Some(999_999))
        })
        .unwrap();
    let (orphans, recovered) = mgr.reconcile_on_startup().unwrap();
    assert_eq!((orphans, recovered), (0, 1));
    assert_eq!(
        mgr.db.with(|c| repo::session_get(c, &id)).unwrap().status,
        "stopped"
    );
}

#[test]
fn terminal_queries_are_not_replayed() {
    use crate::pty::TermQuery as Q;
    let (out, qs) = strip_terminal_queries(
        b"a\x1b[6nb\x1b[cc\x1b[>0cd\x1b]11;?\x07e\x1b[31mred\x1b]0;title\x07",
    );
    assert_eq!(
        qs,
        vec![
            Q::CursorPosition,
            Q::PrimaryAttributes,
            Q::SecondaryAttributes,
            Q::Unanswered
        ]
    );
    assert_eq!(out, b"abcde\x1b[31mred\x1b]0;title\x07".to_vec());
    let (out, qs) = strip_terminal_queries(b"plain \x1b[2J text \x1b[?25l\x1b[?1049h");
    assert!(qs.is_empty());
    assert_eq!(out, b"plain \x1b[2J text \x1b[?25l\x1b[?1049h".to_vec());
    // OpenCode 1.19.6 start-up queries (observed on Linux, F17).
    let (out, qs) = strip_terminal_queries(
        b"\x1b[?2031h\x1b[>0q\x1b[?25l\x1bP+q4d73\x1b\\\x1b[?1016$p\x1b[?2026$p\x1b[?u\x1b[5n\x1b_Gi=31337,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\\x1b[?1049h",
    );
    assert_eq!(out, b"\x1b[?2031h\x1b[?25l\x1b[?1049h".to_vec());
    let replies: Vec<Vec<u8>> = qs.iter().filter_map(Q::default_reply).collect();
    assert_eq!(
        replies,
        vec![
            b"\x1b[?1016;0$y".to_vec(),
            b"\x1b[?2026;0$y".to_vec(),
            b"\x1b[0n".to_vec()
        ]
    );
}

#[test]
fn rejects_invalid_requests() {
    let (mgr, _s, _d) = setup("exit 0");
    let mut r = req(Path::new("/definitely/not/a/dir"));
    assert!(mgr.create(r).is_err());
    r = req(Path::new("."));
    r.provider = "gemini".into();
    assert!(matches!(mgr.create(r), Err(AppError::Validation(_))));
}

#[test]
fn statusline_samples_are_recorded_and_ceiling_notifies_once() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, sink, dir) = setup(long);
    let rec = mgr.create(req(dir.path())).unwrap();
    mgr.db
        .with(|c| repo::setting_set(c, "usage.pauseAtPercent", &serde_json::json!(90)))
        .unwrap();
    let resets = chrono::Utc::now().timestamp() + 3600;
    let send = |pct: f64, cost: f64| {
        mgr.handle_hook(HookMessage {
            token: String::new(),
            session: rec.id.clone(),
            provider: "codex".into(),
            want_reply: false,
            payload: serde_json::json!({ "devcorepilot": "statusline", "data": {
                "model": { "id": "claude-opus-5-5", "display_name": "Opus" },
                "cost": { "total_cost_usd": cost },
                "rate_limits": { "five_hour": { "used_percentage": pct, "resets_at": resets } }
            }}),
        });
    };
    send(50.0, 0.1);
    let status_before = mgr
        .db
        .with(|c| repo::session_get(c, &rec.id))
        .unwrap()
        .status;
    assert!(crate::usage::paused_by_ceiling(&mgr.db, chrono::Utc::now().timestamp()).is_none());
    send(92.0, 0.2);
    send(95.0, 0.3);
    let q = mgr
        .db
        .with(|c| crate::usage::quota_current(c, chrono::Utc::now().timestamp()))
        .unwrap();
    assert_eq!(q.five_hour.unwrap().used_percentage, 95.0);
    assert!(crate::usage::paused_by_ceiling(&mgr.db, chrono::Utc::now().timestamp()).is_some());
    let ceiling_notes = sink
        .notes
        .lock()
        .iter()
        .filter(|(_, b)| b.contains("usage window"))
        .count();
    assert_eq!(ceiling_notes, 1, "one notification per window");
    // Usage data never changes the session status.
    assert_eq!(
        mgr.db
            .with(|c| repo::session_get(c, &rec.id))
            .unwrap()
            .status,
        status_before
    );
    let r = mgr.db.with(|c| crate::usage::report(c, 1)).unwrap();
    assert!((r.total_cost_usd - 0.3).abs() < 1e-9);
    mgr.stop(&rec.id).unwrap();
}

#[test]
fn import_validates_and_never_duplicates_a_running_conversation() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, _sink, dir) = setup(long);
    let cwd = dir.path().to_string_lossy().into_owned();
    let imp = |psid: &str, cwd: &str, fork: bool| ImportRequest {
        provider: "codex".into(),
        provider_session_id: psid.into(),
        cwd: cwd.into(),
        name: None,
        fork,
        cols: None,
        rows: None,
    };
    assert!(
        mgr.import_external(imp("../../etc", &cwd, false)).is_err(),
        "ids are validated"
    );
    assert!(mgr.import_external(imp("x y", &cwd, false)).is_err());
    assert!(
        mgr.import_external(imp("abc", "C:/does/not/exist", false))
            .is_err()
    );
    // A conversation DevCorePilot already runs is not resumed a second time.
    let rec = mgr.create(req(dir.path())).unwrap();
    mgr.db
        .with(|c| repo::session_set_provider_id(c, &rec.id, "thread-77"))
        .unwrap();
    let err = mgr
        .import_external(imp("thread-77", &cwd, false))
        .unwrap_err();
    assert!(err.to_string().contains("already running"), "{err}");
    mgr.stop(&rec.id).unwrap();
}

#[test]
fn scheduled_prompts_are_queued_and_never_typed() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, sink, dir) = setup(long);
    let rec = mgr.create(req(dir.path())).unwrap();
    let now = chrono::Utc::now();
    mgr.db
        .with(|c| {
            crate::organize::schedule_create(
                c,
                &rec.id,
                "Nightly check",
                &(now + chrono::Duration::seconds(30)).to_rfc3339(),
                "once",
                now,
            )
        })
        .unwrap();
    assert_eq!(
        crate::organize::run_due(&mgr, &mgr.db, now),
        0,
        "not due yet"
    );
    let due = now + chrono::Duration::minutes(1);
    assert_eq!(crate::organize::run_due(&mgr, &mgr.db, due), 1);
    let queue = mgr
        .db
        .with(|c| crate::features::queue_list(c, &rec.id))
        .unwrap();
    assert_eq!(queue.iter().filter(|q| q.status == "pending").count(), 1);
    assert_eq!(queue[0].body, "Nightly check");
    let sched = mgr
        .db
        .with(|c| crate::organize::schedule_list(c, Some(&rec.id)))
        .unwrap();
    assert_eq!(
        (sched[0].status.as_str(), sched[0].last_result.as_deref()),
        ("sent", Some("queued"))
    );
    let events = mgr
        .db
        .with(|c| repo::event_list(c, Some(&rec.id), 20))
        .unwrap();
    assert!(events.iter().any(|e| e.kind == "scheduled_prompt_queued"));
    assert!(
        !events.iter().any(|e| e.kind == "queue_prompt_sent"),
        "nothing was typed"
    );
    assert!(
        sink.notes
            .lock()
            .iter()
            .any(|(_, b)| b.contains("Added to the queue"))
    );
    assert_eq!(
        crate::organize::run_due(&mgr, &mgr.db, due),
        0,
        "handled once"
    );
    mgr.stop(&rec.id).unwrap();
}

#[test]
fn a_database_error_at_launch_does_not_leave_the_session_running() {
    let (mgr, _sink, dir) = setup("exit 0");
    mgr.db
        .with(|c| {
            c.execute_batch(
                "CREATE TRIGGER no_start BEFORE UPDATE OF status ON sessions
                 WHEN NEW.status = 'starting' BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
            )?;
            Ok(())
        })
        .unwrap();
    assert!(mgr.create(req(dir.path())).is_err());
    let id: String = mgr
        .db
        .with(|c| Ok(c.query_row("SELECT id FROM sessions", [], |r| r.get(0))?))
        .unwrap();
    // Not "already running" until a restart: it can be deleted or started again.
    assert!(!mgr.is_running(&id), "not registered as running");
}

#[test]
fn a_database_error_after_the_process_started_is_not_a_launch_failure() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, _sink, dir) = setup(long);
    // Recording the PID fails once the process runs.
    mgr.db
        .with(|c| {
            c.execute_batch(
                "CREATE TRIGGER no_pid BEFORE UPDATE OF pid ON sessions
                 WHEN NEW.pid IS NOT NULL BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
            )?;
            Ok(())
        })
        .unwrap();
    let rec = mgr.create(req(dir.path())).unwrap();
    assert!(mgr.is_running(&rec.id));
    let r = mgr.db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert!(r.ended_at.is_none(), "not recorded as failed: {r:?}");
    mgr.stop(&rec.id).unwrap();
    assert!(wait_until(|| !mgr.is_running(&rec.id)));
}

#[test]
fn a_reused_pid_does_not_block_resume_but_a_live_agent_does() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, _sink, dir) = setup(long);
    let rec = mgr.create(req(dir.path())).unwrap();
    mgr.stop(&rec.id).unwrap();
    assert!(wait_until(|| !mgr.is_running(&rec.id)));
    mgr.db
        .with(|c| repo::session_set_provider_id(c, &rec.id, "thread-pid"))
        .unwrap();
    // A process of the same kind still alive: the session may still be running there.
    #[cfg(windows)]
    let mut agent = std::process::Command::new("cmd")
        .args(["/c", "ping -n 30 127.0.0.1 >NUL"])
        .spawn()
        .unwrap();
    #[cfg(not(windows))]
    // `; true` keeps the shell itself running (a lone last command would replace it).
    let mut agent = std::process::Command::new("sh")
        .args(["-c", "sleep 30; true"])
        .spawn()
        .unwrap();
    mgr.db
        .with(|c| repo::session_mark_started(c, &rec.id, Some(agent.id())))
        .unwrap();
    let err = mgr.resume(&rec.id, None, None).unwrap_err().to_string();
    assert!(err.contains("orphaned process"), "{err}");
    let _ = agent.kill();
    let _ = agent.wait();
    // The recorded PID now belongs to a program started long after the session (after a
    // reboot): this test binary, for a session started the day before.
    mgr.db
        .with(|c| {
            repo::session_mark_started(c, &rec.id, Some(std::process::id()))?;
            c.execute(
                "UPDATE sessions SET started_at = ?2 WHERE id = ?1",
                rusqlite::params![
                    rec.id,
                    (chrono::Utc::now() - chrono::Duration::days(1)).to_rfc3339()
                ],
            )?;
            Ok(())
        })
        .unwrap();
    let resumed = mgr.resume(&rec.id, None, None).unwrap();
    assert!(mgr.is_running(&resumed.id));
    mgr.stop_all();
    assert!(wait_until(|| !mgr.is_running(&rec.id)));
}

#[test]
fn an_undelivered_offer_is_requeued_only_by_its_own_turn_end() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, _sink, dir) = setup(long);
    let rec = mgr.create(req(dir.path())).unwrap();
    let stop = || HookMessage {
        token: String::new(),
        session: rec.id.clone(),
        provider: "claude-code".into(),
        payload: serde_json::json!({ "hook_event_name": "Stop" }),
        want_reply: true,
    };
    let status = || {
        mgr.db
            .with(|c| crate::features::queue_list(c, &rec.id))
            .unwrap()[0]
            .status
            .clone()
    };
    mgr.db
        .with(|c| crate::features::queue_add_auto(c, &rec.id, "one"))
        .unwrap();
    // Its own Stop event comes back without the text (the reply was dropped): back in the queue.
    assert!(mgr.turn_end_reply(&stop()).is_some());
    assert_eq!(status(), "sent");
    mgr.handle_hook(stop());
    assert_eq!(status(), "pending");
    // Offered again; its Stop event was seen by another window. A much later Stop does not
    // requeue it (the agent may have run it).
    assert!(mgr.turn_end_reply(&stop()).is_some());
    if let Some(d) = mgr.deliveries.lock().get_mut(&rec.id) {
        d.3 = std::time::Instant::now() - Duration::from_secs(600);
    }
    mgr.handle_hook(stop());
    assert_eq!(status(), "sent");
    mgr.stop(&rec.id).unwrap();
}

#[test]
fn an_orphan_with_any_executable_name_is_terminated() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, _sink, dir) = setup(long);
    let rec = mgr.create(req(dir.path())).unwrap();
    mgr.stop(&rec.id).unwrap();
    assert!(wait_until(|| !mgr.is_running(&rec.id)));
    // An agent set in Settings › Agents with an unusual name, left by a crash.
    #[cfg(windows)]
    let mut agent = std::process::Command::new("ping")
        .args(["-n", "30", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    #[cfg(not(windows))]
    let mut agent = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    mgr.db
        .with(|c| repo::session_mark_started(c, &rec.id, Some(agent.id())))
        .unwrap();
    assert!(mgr.resume(&rec.id, None, None).is_err());
    mgr.kill_orphan(&rec.id).unwrap();
    assert!(
        wait_until(|| agent.try_wait().ok().flatten().is_some()),
        "terminated"
    );
}

#[test]
fn a_queued_prompt_is_offered_once_to_the_conversation_the_user_follows() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, _sink, dir) = setup(long);
    let rec = mgr.create(req(dir.path())).unwrap();
    mgr.db
        .with(|c| repo::session_set_provider_id(c, &rec.id, "thread-main"))
        .unwrap();
    let stop = |thread: &str, delivered: Option<&str>| {
        let mut payload = serde_json::json!({ "hook_event_name": "Stop", "session_id": thread });
        if let Some(t) = delivered {
            payload[crate::pty::DELIVERED_KEY] = serde_json::json!(t);
        }
        HookMessage {
            token: String::new(),
            session: rec.id.clone(),
            provider: "codex".into(),
            payload,
            want_reply: true,
        }
    };
    mgr.db
        .with(|c| crate::features::queue_add_auto(c, &rec.id, "only one"))
        .unwrap();
    // A helper thread sharing the session's hooks never gets the user's queued prompt.
    assert_eq!(mgr.turn_end_reply(&stop("thread-helper", None)), None);
    // The prompt is marked sent before it leaves: if that cannot be written, nothing is offered.
    let set_trigger = |on: bool| {
        mgr.db
            .with(|c| {
                c.execute_batch(if on {
                    "CREATE TRIGGER no_sent BEFORE UPDATE OF status ON prompt_queue_items
                     WHEN NEW.status = 'sent' BEGIN SELECT RAISE(ABORT, 'disk full'); END;"
                } else {
                    "DROP TRIGGER no_sent;"
                })?;
                Ok(())
            })
            .unwrap()
    };
    set_trigger(true);
    assert_eq!(mgr.turn_end_reply(&stop("thread-main", None)), None);
    set_trigger(false);
    let reply = mgr.turn_end_reply(&stop("thread-main", None)).unwrap();
    // A helper thread's Stop in between does not settle the main thread's offer.
    mgr.handle_hook(stop("thread-helper", None));
    mgr.handle_hook(stop("thread-main", Some(&reply)));
    assert_eq!(
        mgr.turn_end_reply(&stop("thread-main", None)),
        None,
        "never offered a second time"
    );
    let items = mgr
        .db
        .with(|c| crate::features::queue_list(c, &rec.id))
        .unwrap();
    assert!(items.iter().all(|q| q.status == "sent"), "{items:?}");
    mgr.stop(&rec.id).unwrap();
}

#[test]
fn turn_end_delivery_picks_flagged_prompts_and_keeps_the_session_working() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, sink, dir) = setup(long);
    let rec = mgr.create(req(dir.path())).unwrap();
    let stop = |extra: serde_json::Value| {
        let mut payload =
            serde_json::json!({ "hook_event_name": "Stop", "last_assistant_message": "done" });
        for (k, v) in extra.as_object().unwrap() {
            payload[k] = v.clone();
        }
        HookMessage {
            token: String::new(),
            session: rec.id.clone(),
            provider: "claude-code".into(),
            payload,
            want_reply: true,
        }
    };
    // Nothing queued, or only a manual (unflagged) prompt: Claude stops normally.
    assert_eq!(mgr.turn_end_reply(&stop(serde_json::json!({}))), None);
    mgr.db
        .with(|c| crate::features::queue_add(c, &rec.id, "manual one"))
        .unwrap();
    assert_eq!(mgr.turn_end_reply(&stop(serde_json::json!({}))), None);
    // A flagged prompt (broadcast / scheduled) is delivered, once.
    mgr.db
        .with(|c| crate::features::queue_add_auto(c, &rec.id, "flagged one"))
        .unwrap();
    // The Stop event that follows says whether the relay got it (the text is attached).
    let delivered = |text: &str| {
        let mut m = stop(serde_json::json!({}));
        m.payload[crate::pty::DELIVERED_KEY] = serde_json::json!(text);
        m
    };
    let sent = |body: &str| {
        mgr.db
            .with(|c| crate::features::queue_list(c, &rec.id))
            .unwrap()
            .into_iter()
            .any(|q| q.body == body && q.status == "sent")
    };
    let reply = mgr.turn_end_reply(&stop(serde_json::json!({}))).unwrap();
    assert!(reply.ends_with("flagged one"));
    // The reply was dropped on its way (Stop without it): still queued, offered again.
    mgr.handle_hook(stop(serde_json::json!({})));
    assert!(!sent("flagged one"));
    assert_eq!(
        mgr.turn_end_reply(&stop(serde_json::json!({}))).as_deref(),
        Some(reply.as_str())
    );
    mgr.handle_hook(delivered(&reply));
    assert!(sent("flagged one"));
    assert_eq!(mgr.turn_end_reply(&stop(serde_json::json!({}))), None);
    // With turn-end delivery on for the session, any pending prompt goes.
    mgr.db
        .with(|c| {
            repo::setting_set(
                c,
                &format!("queue.auto.{}", rec.id),
                &serde_json::json!(true),
            )
        })
        .unwrap();
    let reply = mgr.turn_end_reply(&stop(serde_json::json!({}))).unwrap();
    assert!(reply.ends_with("manual one"));
    mgr.handle_hook(delivered(&reply));
    // Subagent stops, other events and providers without a usable Stop hook never deliver.
    mgr.db
        .with(|c| crate::features::queue_add_auto(c, &rec.id, "later"))
        .unwrap();
    assert_eq!(
        mgr.turn_end_reply(&stop(serde_json::json!({ "agent_id": "a1" }))),
        None
    );
    let mut other = stop(serde_json::json!({}));
    other.provider = "other-agent".into();
    assert_eq!(mgr.turn_end_reply(&other), None);
    // Codex (hooks installed and trusted by the user) gets the same delivery.
    let mut codex = stop(serde_json::json!({}));
    codex.provider = "codex".into();
    let later = mgr.turn_end_reply(&codex).unwrap();
    assert!(later.ends_with("later"));

    // The Stop event that carried a delivery keeps the session Working, without a "done" popup.
    let notes_before = sink.notes.lock().len();
    mgr.handle_hook(delivered(&later));
    let r = mgr.db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_eq!(
        (r.status.as_str(), r.status_confidence.as_str()),
        ("working", "measured")
    );
    assert_eq!(sink.notes.lock().len(), notes_before);
    let events = mgr
        .db
        .with(|c| repo::event_list(c, Some(&rec.id), 20))
        .unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| e.kind == "delivered_at_turn_end")
            .count(),
        3
    );
    mgr.stop(&rec.id).unwrap();
}

#[test]
fn vault_secrets_reach_the_process_environment_and_never_the_activity_log() {
    let script = if cfg!(windows) {
        "echo [%MY_VAULT_SECRET%]> secret-out.txt"
    } else {
        "echo [$MY_VAULT_SECRET] > secret-out.txt"
    };
    let (mgr, _sink, dir) = setup(script);
    let store = Arc::new(crate::secrets::tests::MemoryStore::default());
    mgr.set_secret_store(store.clone());
    crate::secrets::save(
        &mgr.db,
        &*store,
        None,
        "MY_VAULT_SECRET",
        "s3cr3t-value",
        None,
    )
    .unwrap();
    let rec = mgr.create(req(dir.path())).unwrap();
    assert!(wait_until(|| !mgr.is_running(&rec.id)));
    let out = std::fs::read_to_string(dir.path().join("secret-out.txt")).unwrap();
    assert_eq!(out.trim(), "[s3cr3t-value]");
    let events = mgr
        .db
        .with(|c| repo::event_list(c, Some(&rec.id), 50))
        .unwrap();
    let injected = events
        .iter()
        .find(|e| e.kind == "secrets_injected")
        .unwrap();
    assert_eq!(injected.detail.as_deref(), Some("MY_VAULT_SECRET"));
    assert!(
        events
            .iter()
            .all(|e| !e.detail.clone().unwrap_or_default().contains("s3cr3t"))
    );

    // A value missing from the keychain stops the launch, naming only the variable.
    store.0.lock().clear();
    let err = mgr.create(req(dir.path())).unwrap_err().to_string();
    assert!(err.contains("MY_VAULT_SECRET") && !err.contains("s3cr3t"));
}

#[test]
fn shell_sessions_run_the_chosen_shell_without_agent_features() {
    let (mgr, _sink, dir) = setup("unused");
    let sh = crate::providers::shell::available()
        .into_iter()
        .find(|s| s.id == if cfg!(windows) { "cmd" } else { "sh" })
        .expect("cmd / sh available");
    let mut r = req(dir.path());
    r.provider = "shell".into();
    r.shell = Some(sh.id.clone());
    r.initial_prompt = Some("ignored for a shell".into());
    let rec = mgr.create(r).unwrap();
    assert_eq!(rec.provider, "shell");
    assert_eq!(rec.shell.as_deref(), Some(sh.id.as_str()));
    assert!(mgr.is_running(&rec.id));
    // Typing never turns a terminal into an estimated "working" agent.
    assert!(wait_until(|| mgr
        .db
        .with(|c| repo::session_get(c, &rec.id))
        .map(|r| r.status == "unknown" && r.status_confidence == "measured")
        .unwrap_or(false)));
    mgr.write(&rec.id, b"\r").unwrap();
    let r = mgr.db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_eq!(
        (r.status.as_str(), r.status_confidence.as_str()),
        ("unknown", "measured")
    );
    // Type a command as the user would, then exit: the shell really runs in the session's folder.
    let cmd = if cfg!(windows) {
        "echo shell-ok> shell-out.txt\r\nexit\r\n"
    } else {
        "echo shell-ok > shell-out.txt; exit\n"
    };
    mgr.write(&rec.id, cmd.as_bytes()).unwrap();
    assert!(wait_until(|| !mgr.is_running(&rec.id)));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("shell-out.txt"))
            .unwrap()
            .trim(),
        "shell-ok"
    );
    let r = mgr.db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_eq!(r.status, "stopped");
    // Restart opens a new shell in the same folder (nothing to resume).
    let again = mgr.resume(&rec.id, None, None).unwrap();
    assert_eq!(again.id, rec.id);
    assert!(mgr.is_running(&rec.id));
    mgr.stop(&rec.id).unwrap();
    assert!(wait_until(|| !mgr.is_running(&rec.id)));
    // An unknown shell is refused before anything is created.
    let mut bad = req(dir.path());
    bad.provider = "shell".into();
    bad.shell = Some("not-a-shell".into());
    assert!(mgr.create(bad).is_err());
}

#[test]
fn permission_request_says_what_is_asked_once() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, sink, dir) = setup(long);
    let rec = mgr.create(req(dir.path())).unwrap();
    mgr.db
        .with(|c| repo::session_set_provider_id(c, &rec.id, "thread-7"))
        .unwrap();
    mgr.handle_hook(HookMessage {
        token: String::new(),
        session: rec.id.clone(),
        provider: "codex".into(),
        want_reply: false,
        payload: serde_json::json!({"hook_event_name":"PermissionRequest","session_id":"thread-7",
            "tool_name":"Bash","tool_input":{"command":"cargo test"}}),
    });
    let r = mgr.db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_eq!(r.status, "waiting_for_input");
    assert_eq!(
        r.last_message.as_deref(),
        Some("Permission requested: Bash — cargo test")
    );
    // A generic event for the same wait keeps the precise message and does not notify again.
    let run = mgr.get(&rec.id).unwrap();
    mgr.apply_signal(
        &rec.id,
        &run,
        AgentSignal {
            event_name: "Notification".into(),
            state: Some(SessionState::WaitingForInput),
            message: Some("Codex needs your permission".into()),
            notify: Some(NotifyKind::NeedsInput),
            ..Default::default()
        },
        true,
    );
    let r = mgr.db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_eq!(
        r.last_message.as_deref(),
        Some("Permission requested: Bash — cargo test")
    );
    let asks = sink
        .notes
        .lock()
        .iter()
        .filter(|(k, _)| *k == NotificationKind::NeedsInput)
        .count();
    assert_eq!(asks, 1);
    mgr.stop_all();
}

#[test]
fn launch_options_are_stored_and_refused_for_other_agents() {
    let (mgr, _sink, dir) = setup("exit 0");
    let mut r = req(dir.path());
    r.launch = Some(providers::LaunchOptions {
        model: Some("opus".into()),
        ..Default::default()
    });
    // The test agent is Codex: options are for Claude Code only, nothing is started.
    assert!(mgr.create(r).is_err());
    let r = req(dir.path());
    let rec = mgr.create(r).unwrap();
    assert_eq!(rec.launch_options, None);
    let o = providers::LaunchOptions {
        model: Some("opus".into()),
        permission_mode: Some("plan".into()),
        ..Default::default()
    };
    let saved = mgr
        .db
        .with(|c| repo::session_set_launch_options(c, &rec.id, &o))
        .unwrap();
    assert_eq!(saved.launch_options, Some(o));
    mgr.stop_all();
}

#[test]
fn context_warning_is_given_once_until_the_context_goes_down() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, sink, dir) = setup(long);
    let rec = mgr.create(req(dir.path())).unwrap();
    let status = |pct: f64, cost: f64| HookMessage {
        token: String::new(),
        session: rec.id.clone(),
        provider: "codex".into(),
        want_reply: false,
        payload: serde_json::json!({
            "devcorepilot": crate::hooks::STATUSLINE_KIND,
            "data": {"cost": {"total_cost_usd": cost}, "context_window": {"used_percentage": pct, "context_window_size": 200000}}
        }),
    };
    let warnings = || {
        sink.notes
            .lock()
            .iter()
            .filter(|(k, _)| *k == NotificationKind::ContextHigh)
            .count()
    };
    mgr.handle_hook(status(50.0, 0.1));
    assert_eq!(warnings(), 0);
    mgr.handle_hook(status(85.0, 0.2));
    mgr.handle_hook(status(92.0, 0.3));
    assert_eq!(warnings(), 1, "once per crossing");
    // After a compaction the context goes down: the warning is armed again.
    mgr.handle_hook(status(30.0, 0.4));
    mgr.handle_hook(status(81.0, 0.5));
    assert_eq!(warnings(), 2);
    let events = mgr
        .db
        .with(|c| repo::event_list(c, Some(&rec.id), 50))
        .unwrap();
    assert_eq!(
        events.iter().filter(|e| e.kind == "context_high").count(),
        2
    );
    // Off when the setting is 0.
    mgr.db
        .with(|c| repo::setting_set(c, "usage.contextWarnPercent", &serde_json::json!(0)))
        .unwrap();
    mgr.handle_hook(status(20.0, 0.6));
    mgr.handle_hook(status(95.0, 0.7));
    assert_eq!(warnings(), 2);
    mgr.stop_all();
}

#[test]
fn subagents_are_counted_without_changing_the_state() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, _sink, dir) = setup(long);
    let rec = mgr.create(req(dir.path())).unwrap();
    let run = mgr.get(&rec.id).unwrap();
    let change = |c: providers::SubagentChange| AgentSignal {
        event_name: "Subagent".into(),
        subagent: Some(c),
        ..Default::default()
    };
    let before = *run.state.lock();
    mgr.apply_signal(
        &rec.id,
        &run,
        change(providers::SubagentChange::Start(
            "a1".into(),
            "Explore".into(),
        )),
        true,
    );
    mgr.apply_signal(
        &rec.id,
        &run,
        change(providers::SubagentChange::Start("a2".into(), "Plan".into())),
        true,
    );
    assert_eq!(
        mgr.subagents().get(&rec.id),
        Some(&vec!["Explore".to_string(), "Plan".to_string()])
    );
    mgr.apply_signal(
        &rec.id,
        &run,
        change(providers::SubagentChange::Stop("a1".into())),
        true,
    );
    assert_eq!(
        mgr.subagents().get(&rec.id),
        Some(&vec!["Plan".to_string()])
    );
    mgr.apply_signal(
        &rec.id,
        &run,
        change(providers::SubagentChange::Stop("a2".into())),
        true,
    );
    assert!(mgr.subagents().is_empty());
    assert_eq!(*run.state.lock(), before);
    mgr.stop_all();
}

#[test]
fn escape_while_working_shows_ready_estimated_and_sends_nothing() {
    let long = if cfg!(windows) {
        "ping -n 30 127.0.0.1 >NUL"
    } else {
        "sleep 30"
    };
    let (mgr, _sink, dir) = setup(long);
    let rec = mgr.create(req(dir.path())).unwrap();
    let run = mgr.get(&rec.id).unwrap();
    mgr.set_state(&rec.id, &run, SessionState::Working, true, None);
    mgr.write(&rec.id, b"\x1b").unwrap();
    let r = mgr.db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_eq!(
        (r.status.as_str(), r.status_confidence.as_str()),
        ("ready", "estimated")
    );
    // An estimated Ready never lets a prompt be sent.
    assert!(mgr.submit_prompt(&rec.id, "next").is_err());
    // Escape when not working changes nothing.
    mgr.set_state(&rec.id, &run, SessionState::WaitingForInput, true, None);
    mgr.write(&rec.id, b"\x1b").unwrap();
    let r = mgr.db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_eq!(r.status, "waiting_for_input");
    mgr.stop_all();
}
