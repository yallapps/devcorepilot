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
        if !self.setting_bool("notifications.enabled", true) {
            return;
        }
        let key = match kind {
            NotificationKind::NeedsInput => "notifications.needsInput",
            NotificationKind::TurnComplete => "notifications.turnComplete",
            NotificationKind::TurnFailed | NotificationKind::SessionFailed => {
                "notifications.failures"
            }
            NotificationKind::SessionFinished => "notifications.sessionFinished",
        };
        if !self.setting_bool(key, true) {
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
        if let Err(e) = self
            .app
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show()
        {
            log::warn!("notification failed: {e}");
        }
    }
}
