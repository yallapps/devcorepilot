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
                custom_path: Some(exe),
                extra_args: args,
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
    let (out, dsr) = strip_terminal_queries(
        b"a\x1b[6nb\x1b[cc\x1b[>0cd\x1b]11;?\x07e\x1b[31mred\x1b]0;title\x07",
    );
    assert!(dsr);
    assert_eq!(out, b"abcde\x1b[31mred\x1b]0;title\x07".to_vec());
    let (out, dsr) = strip_terminal_queries(b"plain \x1b[2J text");
    assert!(!dsr);
    assert_eq!(out, b"plain \x1b[2J text".to_vec());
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
