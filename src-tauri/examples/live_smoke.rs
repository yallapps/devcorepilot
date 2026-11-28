//! Live smoke test against the REAL installed agent CLIs (not run in CI).
//!
//!   cargo build && cargo run --example live_smoke -- <claude-code|codex> <cwd> "<prompt>" [timeout_secs]
//!
//! Launches the agent through the real SessionManager + hook server + hook relay
//! (target/debug/devcorepilot.exe), behaves like a terminal (answers cursor-position
//! queries only), prints every status transition and stops the session at the end.
//! It never answers trust or permission prompts.

use devcorepilot_lib::db::Database;
use devcorepilot_lib::db::repo::{self, SessionRecord};
use devcorepilot_lib::pty::remote::RemoteBackend;
use devcorepilot_lib::pty::{LocalBackend, PtyBackend, scrollback_dir};
use devcorepilot_lib::session::{
    CreateSessionRequest, NotificationKind, SessionManager, SessionSink,
};
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct PrintSink {
    last: Mutex<String>,
}
impl SessionSink for PrintSink {
    fn session_updated(&self, r: &SessionRecord) {
        let line = format!(
            "{} ({}) psid={:?}",
            r.status, r.status_confidence, r.provider_session_id
        );
        let mut last = self.last.lock();
        if *last != line {
            println!("[status] {line}");
            *last = line;
        }
    }
    fn notify(&self, kind: NotificationKind, title: &str, body: &str) {
        println!(
            "[notify] {kind:?} {title}: {}",
            body.chars().take(120).collect::<String>()
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let provider = args.get(1).cloned().unwrap_or_else(|| "claude-code".into());
    let cwd = args.get(2).cloned().expect("cwd");
    let prompt = args.get(3).cloned();
    let timeout = Duration::from_secs(args.get(4).and_then(|s| s.parse().ok()).unwrap_or(120));

    let relay = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join(if cfg!(windows) {
            "devcorepilot.exe"
        } else {
            "devcorepilot"
        });
    assert!(relay.is_file(), "build the app first: {}", relay.display());

    let dir = tempfile_dir();
    let db = Arc::new(Database::open(&dir.join("smoke.db")).unwrap());
    if let Ok(extra) = std::env::var("DCP_SMOKE_EXTRA") {
        let cfg = repo::ProviderConfig {
            provider: provider.clone(),
            custom_path: None,
            extra_args: extra.split_whitespace().map(String::from).collect(),
            enabled: true,
        };
        db.with(|c| repo::provider_config_set(c, &cfg)).unwrap();
    }
    let sink = Arc::new(PrintSink {
        last: Mutex::new(String::new()),
    });
    // DCP_SMOKE_HOST=1: sessions run in the real detached host process (persistent mode).
    let host_mode = std::env::var_os("DCP_SMOKE_HOST").is_some();
    let remote = host_mode.then(|| {
        RemoteBackend::connect_or_launch_with(&dir, "smoke", Some(&relay)).expect("session host")
    });
    let backend: Arc<dyn PtyBackend> = match &remote {
        Some(r) => {
            println!("[host] connected to devcorepilot-host pid {}", r.hello.pid);
            r.clone()
        }
        None => {
            let b = LocalBackend::new(Some(scrollback_dir(&dir)));
            b.start_hook_server(relay.clone()).unwrap();
            b
        }
    };
    let mut mgr = SessionManager::new(db.clone(), sink.clone(), backend, dir.clone());

    let rec = mgr
        .create(CreateSessionRequest {
            provider,
            project_id: None,
            cwd: Some(cwd),
            name: Some("smoke".into()),
            worktree_path: None,
            initial_prompt: prompt,
            cols: Some(120),
            rows: Some(40),
        })
        .expect("launch");
    println!("[launch] session {} pid {:?}", rec.id, rec.pid);

    let screen = Arc::new(Mutex::new(Vec::<u8>::new()));
    let (m2, id2, s2) = (mgr.clone(), rec.id.clone(), screen.clone());
    mgr.attach(
        &rec.id,
        Box::new(move |b| {
            answer_like_xterm(&m2, &id2, b);
            s2.lock().extend_from_slice(b);
        }),
    )
    .unwrap();

    let start = Instant::now();
    let mut turn_done = false;
    while start.elapsed() < timeout && mgr.is_running(&rec.id) {
        std::thread::sleep(Duration::from_millis(250));
        let r = db.with(|c| repo::session_get(c, &rec.id)).unwrap();
        if r.status == "ready" && r.status_confidence == "measured" && r.last_message.is_some() {
            turn_done = true;
            println!("[result] last agent message: {:?}", r.last_message);
            break;
        }
    }
    if let (Some(ui1), true) = (&remote, turn_done) {
        // Persistent mode: start a second turn, then quit the "UI" while the agent works.
        println!("[host] sending a second prompt, then disconnecting the UI…");
        mgr.submit_prompt(&rec.id, "Reply with exactly SECOND")
            .expect("second prompt");
        ui1.disconnect();
        drop(mgr);
        let pid = rec.pid.unwrap_or_default();
        std::thread::sleep(Duration::from_secs(30));
        println!(
            "[host] agent process alive while no UI is connected: {}",
            devcorepilot_lib::session::process::is_alive(pid as u32)
        );
        let ui2 =
            RemoteBackend::connect_or_launch_with(&dir, "smoke", Some(&relay)).expect("reconnect");
        println!(
            "[host] reconnected: host pid {}, live sessions {}",
            ui2.hello.pid,
            ui2.hello.live.len()
        );
        mgr = SessionManager::new(db.clone(), sink.clone(), ui2.clone(), dir.clone());
        let r = db.with(|c| repo::session_get(c, &rec.id)).unwrap();
        println!(
            "[host] re-adopted: {} · status {} ({}) · last message {:?}",
            mgr.is_running(&rec.id),
            r.status,
            r.status_confidence,
            r.last_message
        );
        let replay = Arc::new(Mutex::new(0usize));
        let (m4, id4, rp) = (mgr.clone(), rec.id.clone(), replay.clone());
        mgr.attach(
            &rec.id,
            Box::new(move |b| {
                answer_like_xterm(&m4, &id4, b);
                *rp.lock() += b.len();
            }),
        )
        .unwrap();
        println!(
            "[host] scrollback replayed to the new UI: {} bytes",
            replay.lock()
        );
    }
    let text = strip_ansi(&String::from_utf8_lossy(&screen.lock()));
    let tail: String = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .rev()
        .take(15)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");
    println!("[screen tail]\n{tail}\n[/screen]");
    println!(
        "[summary] turn completed with measured status: {turn_done}; output bytes: {}",
        screen.lock().len()
    );
    if mgr.is_running(&rec.id) {
        mgr.stop(&rec.id).unwrap();
        let t = Instant::now();
        while mgr.is_running(&rec.id) && t.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let r = db.with(|c| repo::session_get(c, &rec.id)).unwrap();
    println!(
        "[final] status={} exit={:?} psid={:?}",
        r.status, r.exit_code, r.provider_session_id
    );
    if std::env::var_os("DCP_SMOKE_RESUME").is_some() && r.provider_session_id.is_some() {
        println!("[resume] relaunching through the provider's resume mechanism…");
        let resumed = mgr.resume(&rec.id, Some(120), Some(40)).expect("resume");
        println!("[resume] pid {:?}", resumed.pid);
        let (m3, id3) = (mgr.clone(), rec.id.clone());
        mgr.attach(&rec.id, Box::new(move |b| answer_like_xterm(&m3, &id3, b)))
            .unwrap();
        let t = Instant::now();
        let mut ok = false;
        while t.elapsed() < Duration::from_secs(60) && mgr.is_running(&rec.id) {
            std::thread::sleep(Duration::from_millis(250));
            let r = db.with(|c| repo::session_get(c, &rec.id)).unwrap();
            if r.status == "ready" && r.status_confidence == "measured" {
                ok = true;
                break;
            }
        }
        println!("[resume] reached measured ready after resume: {ok}");
        let _ = mgr.stop(&rec.id);
        let t = Instant::now();
        while mgr.is_running(&rec.id) && t.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    if host_mode && let Ok(ui) = RemoteBackend::connect(&dir, "smoke") {
        println!("[host] shutting the host down: {:?}", ui.shutdown(true));
    }
    for e in db
        .with(|c| repo::event_list(c, Some(&rec.id), 50))
        .unwrap()
        .iter()
        .rev()
    {
        println!(
            "[event] {} {}",
            e.kind,
            e.detail
                .as_deref()
                .unwrap_or("")
                .chars()
                .take(100)
                .collect::<String>()
        );
    }
}

/// Answer the same terminal queries xterm.js answers in the real app.
fn answer_like_xterm(m: &SessionManager, id: &str, b: &[u8]) {
    let has = |pat: &[u8]| b.windows(pat.len()).any(|w| w == pat);
    if has(b"\x1b[6n") {
        let _ = m.write(id, b"\x1b[1;1R");
    }
    if has(b"\x1b[c") || has(b"\x1b[0c") {
        let _ = m.write(id, b"\x1b[?1;2c");
    }
    if has(b"\x1b]10;?") {
        let _ = m.write(id, b"\x1b]10;rgb:e7e7/eaea/f0f0\x1b\\");
    }
    if has(b"\x1b]11;?") {
        let _ = m.write(id, b"\x1b]11;rgb:0a0a/0c0c/1010\x1b\\");
    }
}

fn tempfile_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("dcp-smoke-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for n in chars.by_ref() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    for n in chars.by_ref() {
                        if n == '\x07' {
                            break;
                        }
                    }
                }
                _ => {
                    chars.next();
                }
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}
