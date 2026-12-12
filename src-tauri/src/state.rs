use crate::db::Database;
use crate::db::repo::{self, SessionRecord};
use crate::session::{NotificationKind, SessionManager, SessionSink};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

pub struct AppState {
    pub db: Arc<Database>,
    pub sessions: Arc<SessionManager>,
    pub data_dir: PathBuf,
    pub quitting: AtomicBool,
    /// Why the detached session host is not used, if persistent mode is on but unavailable.
    pub backend_note: Option<String>,
}

/// Bridges session events to the webview and to native OS notifications.
pub struct TauriSink {
    pub app: AppHandle,
    pub db: Arc<Database>,
    pub data_dir: PathBuf,
    /// Notifications waiting to be grouped (see `notifier::GROUP_WINDOW_MS`).
    pub pending: Arc<crate::notifier::Batcher>,
}

impl TauriSink {
    fn setting_bool(&self, key: &str, default: bool) -> bool {
        self.db
            .with(|c| repo::setting_get(c, key))
            .ok()
            .flatten()
            .and_then(|v| v.as_bool())
            .unwrap_or(default)
    }
}

impl SessionSink for TauriSink {
    fn session_updated(&self, rec: &SessionRecord) {
        let _ = self.app.emit("session-updated", rec);
    }
    fn backend_changed(&self) {
        let _ = self.app.emit("session-backend-changed", ());
    }
    fn usage_updated(&self) {
        let _ = self.app.emit("usage-updated", ());
    }
    fn subagents_changed(&self, session_id: &str, agents: &[String]) {
        let _ = self.app.emit(
            "session-subagents",
            serde_json::json!({ "id": session_id, "agents": agents }),
        );
    }

    /// Opt-in AI memory: summarize the session in the background once it ended (consent, auto
    /// mode, a real turn and quota headroom are all checked by `should_auto_summarize`).
    fn session_ended(&self, rec: &SessionRecord) {
        if !crate::memory::should_auto_summarize(&self.db, rec) {
            return;
        }
        let (db, dir, app, id) = (
            self.db.clone(),
            self.data_dir.clone(),
            self.app.clone(),
            rec.id.clone(),
        );
        std::thread::spawn(
            move || match crate::memory::summarize_session(&db, &dir, &id) {
                Ok(_) => {
                    let _ = app.emit("memory-updated", ());
                }
                Err(e) => {
                    log::warn!("automatic memory summary failed for {id}: {e}");
                    let _ = db.with(|c| {
                        repo::event_insert(c, &id, "memory_summary_failed", Some(&e.to_string()))
                    });
                }
            },
        );
    }

    fn notify(&self, kind: NotificationKind, title: &str, body: &str) {
        self.enqueue(kind, None, title, body);
    }

    fn notify_session(&self, kind: NotificationKind, session_id: &str, title: &str, body: &str) {
        self.enqueue(kind, Some(session_id), title, body);
    }
}

impl TauriSink {
    /// Filter, then queue for grouping: the first notification of a burst schedules the flush.
    fn enqueue(&self, kind: NotificationKind, session_id: Option<&str>, title: &str, body: &str) {
        let get = |k: &str| {
            self.db
                .with(|c| repo::setting_get(c, k))
                .ok()
                .flatten()
                .and_then(|v| v.as_bool())
        };
        let filter = crate::notifier::Filter { get: &get };
        if !filter.allows(kind, session_id) {
            return;
        }
        if self.setting_bool("notifications.onlyWhenUnfocused", true) {
            let focused = self
                .app
                .get_webview_window("main")
                .and_then(|w| Some(w.is_focused().ok()? && w.is_visible().ok()?))
                .unwrap_or(false);
            if focused {
                return;
            }
        }
        let note = crate::notifier::Note {
            kind,
            session_id: session_id.map(String::from),
            title: title.to_string(),
            body: body.to_string(),
        };
        if !self.setting_bool("notifications.group", true) {
            show(&self.app, &self.db, &[note]);
            return;
        }
        if self.pending.push(note) {
            let (app, db, pending) = (self.app.clone(), self.db.clone(), self.pending.clone());
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(
                    crate::notifier::GROUP_WINDOW_MS,
                ));
                let notes = pending.take();
                show(&app, &db, &notes);
            });
        }
    }
}

/// Show one native notification for `notes`; a click opens the session it is about.
fn show(app: &AppHandle, db: &Database, notes: &[crate::notifier::Note]) {
    let Some(out) = crate::notifier::group(notes) else {
        return;
    };
    let sound = db
        .with(|c| repo::setting_get(c, "notifications.sound"))
        .ok()
        .flatten()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut b = app
        .notification()
        .builder()
        .title(&out.title)
        .body(&out.body);
    if let Some(id) = &out.session_id {
        b = b.extra("sessionId", id);
    }
    if sound {
        b = b.sound(crate::notifier::sound_name());
    }
    if let Err(e) = b.show() {
        log::warn!("notification failed: {e}");
    }
}
