//! Real processes, real PTYs, real loopback host. No agent CLI required.

use super::host::{self, EndpointFile};
use super::protocol::{self, HELLO, Hello, PROTOCOL_VERSION};
use super::remote::RemoteBackend;
use super::*;
use crate::db::Database;
use crate::db::repo::{self, ProviderConfig, SessionRecord};
use crate::session::{CreateSessionRequest, NotificationKind, SessionManager, SessionSink};
use std::sync::mpsc;
use std::time::Instant;

fn shell(script: &str) -> (String, Vec<String>) {
    if cfg!(windows) {
        let comspec =
            std::env::var("ComSpec").unwrap_or_else(|_| "C:\\Windows\\System32\\cmd.exe".into());
        (comspec, vec!["/d".into(), "/c".into(), script.into()])
    } else {
        ("/bin/sh".into(), vec!["-c".into(), script.into()])
    }
}

/// Prints `first`, waits ~`secs` seconds, prints `second`, exits.
fn two_phase(secs: u32) -> String {
    if cfg!(windows) {
        format!(
            "echo first-line & ping -n {} 127.0.0.1 >NUL & echo second-line",
            secs + 1
        )
    } else {
        format!("echo first-line; sleep {secs}; echo second-line")
    }
}

fn spec(script: &str, cwd: &Path) -> SpawnSpec {
    let (program, args) = shell(script);
    SpawnSpec {
        program,
        args,
        cwd: cwd.to_string_lossy().into_owned(),
        env: crate::session::agent_environment(&[]),
        cols: 100,
        rows: 30,
    }
}

fn wait_until(secs: u64, mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Run a host in this process (as the detached process would) and return its endpoint.
fn start_host(data_dir: &Path) -> EndpointFile {
    let (tx, rx) = mpsc::channel();
    let d = data_dir.to_path_buf();
    std::thread::spawn(move || host::serve(&d, "test", Some(tx)));
    rx.recv_timeout(Duration::from_secs(10))
        .expect("host ready")
}

type Events = Arc<Mutex<Vec<(BackendEvent, bool)>>>;

fn record_events(b: &dyn PtyBackend) -> Events {
    let ev: Events = Arc::default();
    let e2 = ev.clone();
    b.set_event_handler(Arc::new(move |e, replayed| e2.lock().push((e, replayed))));
    ev
}

fn exit_of(ev: &Events, sid: &str) -> Option<(Option<i64>, bool, bool)> {
    ev.lock().iter().find_map(|(e, r)| match e {
        BackendEvent::Exited { id, code, success } if id == sid => Some((*code, *success, *r)),
        _ => None,
    })
}

#[test]
fn local_backend_streams_reports_exit_and_saves_scrollback() {
    let dir = tempfile::tempdir().unwrap();
    let sb = scrollback_dir(dir.path());
    let b = LocalBackend::new(Some(sb.clone()));
    let ev = record_events(&*b);
    let sid = id();
    b.spawn(&sid, spec(&two_phase(1), dir.path())).unwrap();
    assert!(
        b.spawn(&sid, spec("echo x", dir.path())).is_err(),
        "no duplicate owner"
    );
    let out = Arc::new(Mutex::new(Vec::new()));
    let o2 = out.clone();
    std::thread::sleep(Duration::from_millis(400));
    b.attach(&sid, Box::new(move |d| o2.lock().extend_from_slice(d)))
        .unwrap();
    assert!(wait_until(20, || exit_of(&ev, &sid).is_some()));
    let (code, success, replayed) = exit_of(&ev, &sid).unwrap();
    assert_eq!((code, success, replayed), (Some(0), true, false));
    let text = String::from_utf8_lossy(&out.lock()).into_owned();
    assert!(
        text.contains("first-line") && text.contains("second-line"),
        "{text:?}"
    );
    assert!(b.live().is_empty());
    let saved = read_saved_scrollback(&sb, &sid).expect("scrollback saved on exit");
    assert!(String::from_utf8_lossy(&saved).contains("second-line"));
    delete_saved_scrollback(&sb, &sid);
    assert!(read_saved_scrollback(&sb, &sid).is_none());
    assert!(
        read_saved_scrollback(&sb, "../../etc/passwd").is_none(),
        "ids are validated"
    );
}

#[test]
fn host_rejects_bad_token() {
    let dir = tempfile::tempdir().unwrap();
    let ep = start_host(dir.path());
    let mut s = std::net::TcpStream::connect(("127.0.0.1", ep.port)).unwrap();
    protocol::write_json(
        &mut s,
        HELLO,
        &Hello {
            token: "wrong".into(),
            protocol: PROTOCOL_VERSION,
            client_version: "x".into(),
        },
    )
    .unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    assert!(
        protocol::read_frame(&mut s).is_err(),
        "connection closed without HELLO_OK"
    );
    let bad = EndpointFile {
        token: "nope".into(),
        ..ep.clone()
    };
    assert!(RemoteBackend::connect_to(&bad, "t").is_err());
    assert!(RemoteBackend::connect_to(&ep, "t").is_ok());
}

#[test]
fn host_keeps_sessions_across_ui_disconnect_and_replays_events() {
    let dir = tempfile::tempdir().unwrap();
    let ep = start_host(dir.path());
    assert_eq!(host::read_endpoint(dir.path()).unwrap().port, ep.port);

    // UI #1 starts a session and watches it.
    let ui1 = RemoteBackend::connect_to(&ep, "t").unwrap();
    assert_eq!(ui1.kind(), BackendKind::DetachedHost);
    assert!(
        ui1.hook_endpoint().is_some(),
        "the host owns the hook server"
    );
    let ev1 = record_events(&*ui1);
    let sid = id();
    let pid = ui1.spawn(&sid, spec(&two_phase(3), dir.path())).unwrap();
    assert!(pid.is_some());
    let out1 = Arc::new(Mutex::new(Vec::new()));
    ui1.attach(&sid, view(&ui1, &sid, out1.clone())).unwrap();
    assert!(wait_until(10, || String::from_utf8_lossy(&out1.lock())
        .contains("first-line")));
    ui1.resize(&sid, 90, 25).unwrap();

    // UI #1 goes away (Quit). The session keeps running in the host.
    ui1.disconnect();
    assert!(wait_until(5, || !ui1.is_connected()));
    assert!(
        !ev1.lock()
            .iter()
            .any(|(e, _)| matches!(e, BackendEvent::HostLost)),
        "an intentional disconnect is not a lost host"
    );

    // UI #2 reconnects while the session is still alive and gets its scrollback back.
    let ui2 = RemoteBackend::connect_to(&ep, "t").unwrap();
    assert_eq!(
        ui2.hello
            .live
            .iter()
            .map(|l| l.id.as_str())
            .collect::<Vec<_>>(),
        vec![sid.as_str()]
    );
    let out2 = Arc::new(Mutex::new(Vec::new()));
    ui2.attach(&sid, view(&ui2, &sid, out2.clone())).unwrap();
    assert!(
        String::from_utf8_lossy(&out2.lock()).contains("first-line"),
        "scrollback replayed to the new UI"
    );
    ui2.disconnect();

    // The process exits while no UI is connected: the exit is queued…
    assert!(wait_until(20, || !ui2.is_connected()));
    std::thread::sleep(Duration::from_secs(5));

    // …and replayed to the next UI, flagged as replayed.
    let ui3 = RemoteBackend::connect_to(&ep, "t").unwrap();
    assert!(ui3.hello.live.is_empty());
    let ev3 = record_events(&*ui3);
    assert!(wait_until(5, || exit_of(&ev3, &sid).is_some()));
    assert_eq!(exit_of(&ev3, &sid).unwrap(), (Some(0), true, true));
    let saved = read_saved_scrollback(&scrollback_dir(dir.path()), &sid).unwrap();
    assert!(String::from_utf8_lossy(&saved).contains("second-line"));
    // Invalid ids never reach the PTY layer.
    assert!(ui3.spawn("not-a-uuid", spec("echo x", dir.path())).is_err());
}

#[test]
fn host_kill_and_shutdown_with_stop() {
    let dir = tempfile::tempdir().unwrap();
    let ep = start_host(dir.path());
    let ui = RemoteBackend::connect_to(&ep, "t").unwrap();
    let ev = record_events(&*ui);
    let (a, b) = (id(), id());
    ui.spawn(&a, spec(&two_phase(30), dir.path())).unwrap();
    ui.spawn(&b, spec(&two_phase(30), dir.path())).unwrap();
    assert_eq!(ui.live().len(), 2);
    ui.kill(&a).unwrap();
    assert!(wait_until(10, || exit_of(&ev, &a).is_some()));
    assert!(ui.shutdown(false).is_err(), "refuses while sessions run");
    ui.shutdown(true).unwrap();
    assert!(wait_until(10, || exit_of(&ev, &b).is_some()));
    assert!(ui.live().is_empty());
}

// ───────────── session manager over the host ─────────────

#[derive(Default)]
struct Sink {
    notes: Mutex<Vec<NotificationKind>>,
}
impl SessionSink for Sink {
    fn session_updated(&self, _: &SessionRecord) {}
    fn notify(&self, kind: NotificationKind, _: &str, _: &str) {
        self.notes.lock().push(kind);
    }
}

#[test]
fn new_ui_readopts_running_session_and_records_exit() {
    let dir = tempfile::tempdir().unwrap();
    let ep = start_host(dir.path());
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let (exe, args) = shell(&two_phase(4));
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

    let ui1 = RemoteBackend::connect_to(&ep, "t").unwrap();
    let mgr1 = SessionManager::new(
        db.clone(),
        Arc::new(Sink::default()),
        ui1.clone(),
        dir.path().into(),
    );
    let rec = mgr1
        .create(CreateSessionRequest {
            provider: "codex".into(),
            project_id: None,
            cwd: Some(dir.path().to_string_lossy().into_owned()),
            name: Some("persist".into()),
            worktree_path: None,
            initial_prompt: None,
            cols: Some(100),
            rows: Some(30),
            include_memory: None,
            shell: None,
            launch: None,
        })
        .unwrap();
    assert!(mgr1.is_running(&rec.id));
    // Quit the UI without stopping sessions.
    ui1.disconnect();
    drop(mgr1);

    let ui2 = RemoteBackend::connect_to(&ep, "t").unwrap();
    let sink2 = Arc::new(Sink::default());
    let mgr2 = SessionManager::new(db.clone(), sink2.clone(), ui2, dir.path().into());
    assert!(
        mgr2.is_running(&rec.id),
        "the new UI re-adopts the live session"
    );
    let events = db.with(|c| repo::event_list(c, Some(&rec.id), 20)).unwrap();
    assert!(events.iter().any(|e| e.kind == "reattached"));
    assert_eq!(
        mgr2.reconcile_on_startup().unwrap(),
        (0, 0),
        "not mistaken for an orphan"
    );
    let got = Arc::new(Mutex::new(Vec::new()));
    let g = got.clone();
    let (wm, wid) = (Arc::downgrade(&mgr2), rec.id.clone());
    mgr2.attach(
        &rec.id,
        Box::new(move |d| {
            if d.windows(4).any(|w| w == b"[6n")
                && let Some(m) = wm.upgrade()
            {
                let _ = m.write(&wid, b"[1;1R");
            }
            g.lock().extend_from_slice(d);
        }),
    )
    .unwrap();
    let ok = wait_until(10, || {
        String::from_utf8_lossy(&got.lock()).contains("first-line")
    });
    assert!(
        ok,
        "replay: {:?} running={} events={:?}",
        String::from_utf8_lossy(&got.lock()),
        mgr2.is_running(&rec.id),
        db.with(|c| repo::event_list(c, Some(&rec.id), 20))
            .unwrap()
            .iter()
            .map(|e| e.kind.clone())
            .collect::<Vec<_>>()
    );
    assert!(wait_until(20, || !mgr2.is_running(&rec.id)));
    let r = db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_eq!((r.status.as_str(), r.exit_code), ("stopped", Some(0)));
    assert!(
        sink2
            .notes
            .lock()
            .contains(&NotificationKind::SessionFinished)
    );
    assert!(mgr2.saved_scrollback(&rec.id).is_some());
}

#[test]
fn exit_while_ui_closed_is_recorded_without_notification() {
    let dir = tempfile::tempdir().unwrap();
    let ep = start_host(dir.path());
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let (exe, args) = shell(&two_phase(1));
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
    let ui1 = RemoteBackend::connect_to(&ep, "t").unwrap();
    let mgr1 = SessionManager::new(
        db.clone(),
        Arc::new(Sink::default()),
        ui1.clone(),
        dir.path().into(),
    );
    let rec = mgr1
        .create(CreateSessionRequest {
            provider: "codex".into(),
            project_id: None,
            cwd: Some(dir.path().to_string_lossy().into_owned()),
            name: None,
            worktree_path: None,
            initial_prompt: None,
            cols: None,
            rows: None,
            include_memory: None,
            shell: None,
            launch: None,
        })
        .unwrap();
    ui1.disconnect();
    drop(mgr1);
    std::thread::sleep(Duration::from_secs(5));
    let sink2 = Arc::new(Sink::default());
    let mgr2 = SessionManager::new(
        db.clone(),
        sink2.clone(),
        RemoteBackend::connect_to(&ep, "t").unwrap(),
        dir.path().into(),
    );
    assert!(!mgr2.is_running(&rec.id));
    let r = db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert_eq!((r.status.as_str(), r.exit_code), ("stopped", Some(0)));
    assert!(
        sink2.notes.lock().is_empty(),
        "no popup for things that happened while closed"
    );
}

/// A terminal view over the host: records output and answers cursor-position requests like
/// xterm.js does (ConPTY blocks until they are answered when a view is attached).
fn view(b: &Arc<RemoteBackend>, sid: &str, out: Arc<Mutex<Vec<u8>>>) -> OutputFn {
    let weak = Arc::downgrade(b);
    let sid = sid.to_string();
    Box::new(move |d| {
        if d.windows(4).any(|w| w == b"\x1b[6n")
            && let Some(b) = weak.upgrade()
        {
            let _ = b.write(&sid, b"\x1b[1;1R");
        }
        out.lock().extend_from_slice(d);
    })
}

#[test]
fn ui_reconnects_and_keeps_sessions_when_host_connection_drops() {
    let dir = tempfile::tempdir().unwrap();
    let ep = start_host(dir.path());
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let (exe, args) = shell(&two_phase(30));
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
    let mgr = SessionManager::new(
        db.clone(),
        Arc::new(Sink::default()),
        RemoteBackend::connect_to(&ep, "t").unwrap(),
        dir.path().into(),
    );
    let reconnects = Arc::new(Mutex::new(0));
    let (r2, ep2) = (reconnects.clone(), ep.clone());
    mgr.set_reconnector(Box::new(move || {
        *r2.lock() += 1;
        RemoteBackend::connect_to(&ep2, "t")
            .ok()
            .map(|b| b as Arc<dyn PtyBackend>)
    }));
    let rec = mgr
        .create(CreateSessionRequest {
            provider: "codex".into(),
            project_id: None,
            cwd: Some(dir.path().to_string_lossy().into_owned()),
            name: None,
            worktree_path: None,
            initial_prompt: None,
            cols: None,
            rows: None,
            include_memory: None,
            shell: None,
            launch: None,
        })
        .unwrap();
    // Another client takes the host connection: ours drops without warning.
    let intruder = RemoteBackend::connect_to(&ep, "x").unwrap();
    assert!(wait_until(10, || *reconnects.lock() == 1));
    assert!(
        wait_until(5, || !intruder.is_connected()),
        "the UI took the host back"
    );
    assert!(
        mgr.is_running(&rec.id),
        "the session survived the connection loss"
    );
    let r = db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert!(r.ended_at.is_none(), "not recorded as lost: {r:?}");
    mgr.stop(&rec.id).unwrap();
    assert!(wait_until(10, || !mgr.is_running(&rec.id)));
}

#[test]
fn a_second_drop_soon_after_keeps_sessions_and_reconnects_later() {
    let dir = tempfile::tempdir().unwrap();
    let ep = start_host(dir.path());
    let db = Arc::new(Database::open(&dir.path().join("t.db")).unwrap());
    let (exe, args) = shell(&two_phase(30));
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
    let sink = Arc::new(Sink::default());
    let mgr = SessionManager::new(
        db.clone(),
        sink.clone(),
        RemoteBackend::connect_to(&ep, "t").unwrap(),
        dir.path().into(),
    );
    mgr.set_reconnect_window(Duration::from_secs(3));
    // The host process keeps running: a loss means another window took it.
    let host_pid = ep.pid;
    mgr.set_host_probe(Box::new(move || {
        crate::session::process::is_alive(host_pid)
    }));
    let reconnects = Arc::new(Mutex::new(0));
    let (r2, ep2) = (reconnects.clone(), ep.clone());
    mgr.set_reconnector(Box::new(move || {
        *r2.lock() += 1;
        RemoteBackend::connect_to(&ep2, "t")
            .ok()
            .map(|b| b as Arc<dyn PtyBackend>)
    }));
    let rec = mgr
        .create(CreateSessionRequest {
            provider: "codex".into(),
            project_id: None,
            cwd: Some(dir.path().to_string_lossy().into_owned()),
            name: None,
            worktree_path: None,
            initial_prompt: None,
            cols: None,
            rows: None,
            include_memory: None,
            shell: None,
            launch: None,
        })
        .unwrap();
    let first = RemoteBackend::connect_to(&ep, "x").unwrap();
    assert!(wait_until(10, || *reconnects.lock() == 1));
    assert!(
        wait_until(5, || !first.is_connected()),
        "the UI took the host back"
    );
    // A second drop inside the window: nothing is recorded as ended, no failure notice.
    let second = RemoteBackend::connect_to(&ep, "y").unwrap();
    assert!(wait_until(5, || second.is_connected()));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(*reconnects.lock(), 1);
    assert!(mgr.is_running(&rec.id), "kept while the state is unknown");
    let r = db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert!(r.ended_at.is_none(), "not recorded as lost: {r:?}");
    // Taken twice by another window: this one does not take it back, even later (no fight).
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(*reconnects.lock(), 1);
    assert!(second.is_connected(), "the other window keeps the host");
    assert!(mgr.is_running(&rec.id));
    let r = db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    assert!(r.ended_at.is_none(), "still not lost: {r:?}");
    assert!(
        !sink.notes.lock().contains(&NotificationKind::SessionFailed),
        "no failure notice"
    );
    // The user acts in this window: it takes the host back.
    mgr.write(&rec.id, b" ").unwrap();
    assert_eq!(*reconnects.lock(), 2);
    assert!(wait_until(5, || !second.is_connected()));
    mgr.stop(&rec.id).unwrap();
    assert!(wait_until(10, || !mgr.is_running(&rec.id)));
}

#[test]
fn a_late_turn_end_answer_is_neither_sent_nor_recorded_as_delivered() {
    use std::io::{BufRead, BufReader, Write};
    let dir = tempfile::tempdir().unwrap();
    let ep = start_host(dir.path());
    let ui = RemoteBackend::connect_to(&ep, "t").unwrap();
    let ev = record_events(&*ui);
    ui.set_hook_responder(Arc::new(|_| {
        std::thread::sleep(crate::hooks::REPLY_DEADLINE + Duration::from_millis(300));
        Some("too late".to_string())
    }));
    let hook = ui.hook_endpoint().unwrap();
    let mut s = std::net::TcpStream::connect(("127.0.0.1", hook.port)).unwrap();
    let sid = id();
    let msg = crate::hooks::HookMessage {
        token: crate::hooks::session_token(&hook.token, &sid),
        session: sid,
        provider: "claude-code".into(),
        payload: serde_json::json!({ "hook_event_name": "Stop" }),
        want_reply: true,
    };
    s.write_all((serde_json::to_string(&msg).unwrap() + "\n").as_bytes())
        .unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).unwrap();
    let v: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert!(v["block"].is_null(), "nothing delivered: {line}");
    assert!(wait_until(5, || {
        ev.lock().iter().any(|(e, _)| {
            matches!(e, BackendEvent::Hook { message }
                if message.payload["hook_event_name"] == "Stop"
                    && message.payload.get(DELIVERED_KEY).is_none())
        })
    }));
}

#[test]
fn host_asks_the_ui_for_turn_end_delivery() {
    use std::io::{BufRead, BufReader, Write};
    let dir = tempfile::tempdir().unwrap();
    let ep = start_host(dir.path());
    let ui = RemoteBackend::connect_to(&ep, "t").unwrap();
    let ev = record_events(&*ui);
    ui.set_hook_responder(Arc::new(|m| {
        (m.payload["hook_event_name"] == "Stop").then(|| "queued prompt".to_string())
    }));
    let hook = ui.hook_endpoint().unwrap();
    let mut s = std::net::TcpStream::connect(("127.0.0.1", hook.port)).unwrap();
    let sid = id();
    let msg = crate::hooks::HookMessage {
        token: crate::hooks::session_token(&hook.token, &sid),
        session: sid,
        provider: "claude-code".into(),
        payload: serde_json::json!({ "hook_event_name": "Stop" }),
        want_reply: true,
    };
    s.write_all((serde_json::to_string(&msg).unwrap() + "\n").as_bytes())
        .unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).unwrap();
    let v: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        v["block"], "queued prompt",
        "the UI's answer travels back through the host"
    );
    assert!(wait_until(5, || {
        ev.lock().iter().any(|(e, _)| {
            matches!(e,
        BackendEvent::Hook { message } if message.payload[DELIVERED_KEY] == "queued prompt")
        })
    }));
}
