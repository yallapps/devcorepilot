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
