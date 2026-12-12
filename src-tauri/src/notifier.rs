//! Native notifications (Lot A.7): per-kind and per-session filtering, grouping of notifications
//! that arrive together, optional sound, and the session to open when one is clicked.

use crate::session::NotificationKind;

/// Notifications arriving within this window are shown as one.
pub const GROUP_WINDOW_MS: u64 = 2000;

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub kind: NotificationKind,
    pub session_id: Option<String>,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outgoing {
    pub title: String,
    pub body: String,
    /// Session opened when the notification is clicked.
    pub session_id: Option<String>,
}

/// Settings that decide whether a notification is shown (read from the settings table).
pub struct Filter<'a> {
    pub get: &'a dyn Fn(&str) -> Option<bool>,
}

impl Filter<'_> {
    fn flag(&self, key: &str, default: bool) -> bool {
        (self.get)(key).unwrap_or(default)
    }

    pub fn allows(&self, kind: NotificationKind, session_id: Option<&str>) -> bool {
        if !self.flag("notifications.enabled", true) {
            return false;
        }
        let key = match kind {
            NotificationKind::NeedsInput => "notifications.needsInput",
            NotificationKind::TurnComplete => "notifications.turnComplete",
            NotificationKind::TurnFailed | NotificationKind::SessionFailed => {
                "notifications.failures"
            }
            NotificationKind::SessionFinished => "notifications.sessionFinished",
            NotificationKind::ContextHigh => "notifications.contextHigh",
        };
        if !self.flag(key, true) {
            return false;
        }
        !session_id.is_some_and(|id| self.flag(&format!("notifications.muted.{id}"), false))
    }
}

/// One notification for a burst: the single one as is, or a summary that opens the session
/// needing input first.
pub fn group(notes: &[Note]) -> Option<Outgoing> {
    match notes {
        [] => None,
        [one] => Some(Outgoing {
            title: one.title.clone(),
            body: one.body.clone(),
            session_id: one.session_id.clone(),
        }),
        many => {
            let needs = many
                .iter()
                .filter(|n| n.kind == NotificationKind::NeedsInput)
                .count();
            let title = if needs > 0 {
                format!("{} updates · {needs} need your input", many.len())
            } else {
                format!("{} agent updates", many.len())
            };
            let mut lines: Vec<String> = many
                .iter()
                .take(4)
                .map(|n| {
                    let who = n.title.split(" · ").last().unwrap_or(&n.title);
                    format!("{who}: {}", n.body.chars().take(80).collect::<String>())
                })
                .collect();
            if many.len() > 4 {
                lines.push(format!("+{} more", many.len() - 4));
            }
            let first = many
                .iter()
                .find(|n| n.kind == NotificationKind::NeedsInput)
                .unwrap_or(&many[0]);
            Some(Outgoing {
                title,
                body: lines.join("\n"),
                session_id: first.session_id.clone(),
            })
        }
    }
}

/// Collects the notifications of a burst. `push` returns true for the first one, which is the
/// caller's cue to schedule `take` after [`GROUP_WINDOW_MS`].
#[derive(Default)]
pub struct Batcher {
    pending: parking_lot::Mutex<Vec<Note>>,
}

impl Batcher {
    pub fn push(&self, note: Note) -> bool {
        let mut p = self.pending.lock();
        p.push(note);
        p.len() == 1
    }

    pub fn take(&self) -> Vec<Note> {
        std::mem::take(&mut *self.pending.lock())
    }
}

/// System sound name understood by each platform's notification service.
pub fn sound_name() -> &'static str {
    if cfg!(windows) {
        "Default"
    } else if cfg!(target_os = "macos") {
        "default"
    } else {
        "message-new-instant"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn note(kind: NotificationKind, id: &str, who: &str, body: &str) -> Note {
        Note {
            kind,
            session_id: Some(id.into()),
            title: format!("Claude Code · {who}"),
            body: body.into(),
        }
    }

    #[test]
    fn single_notification_is_kept_and_bursts_are_summarized() {
        assert_eq!(group(&[]), None);
        let one = group(&[note(NotificationKind::TurnComplete, "a", "Auth", "Done")]).unwrap();
        assert_eq!(one.title, "Claude Code · Auth");
        assert_eq!(one.session_id.as_deref(), Some("a"));

        let burst: Vec<Note> = vec![
            note(NotificationKind::TurnComplete, "a", "Auth", "Done"),
            note(NotificationKind::NeedsInput, "b", "Billing", "Allow Bash?"),
            note(NotificationKind::TurnComplete, "c", "Docs", "Done"),
            note(NotificationKind::TurnComplete, "d", "UI", "Done"),
            note(
                NotificationKind::SessionFinished,
                "e",
                "API",
                "Session ended",
            ),
        ];
        let g = group(&burst).unwrap();
        assert_eq!(g.title, "5 updates · 1 need your input");
        assert_eq!(
            g.session_id.as_deref(),
            Some("b"),
            "the session waiting for input opens first"
        );
        assert!(g.body.starts_with("Auth: Done\nBilling: Allow Bash?"));
        assert!(g.body.ends_with("+1 more"));
    }

    #[test]
    fn batcher_signals_the_first_note_and_hands_over_the_burst() {
        let b = Batcher::default();
        assert!(b.push(note(NotificationKind::TurnComplete, "a", "A", "x")));
        assert!(!b.push(note(NotificationKind::NeedsInput, "b", "B", "y")));
        let burst = b.take();
        assert_eq!(burst.len(), 2);
        assert_eq!(group(&burst).unwrap().session_id.as_deref(), Some("b"));
        assert!(b.take().is_empty());
        assert!(
            b.push(note(NotificationKind::TurnComplete, "c", "C", "z")),
            "a new burst starts"
        );
    }

    #[test]
    fn filter_respects_global_kind_and_per_session_mute() {
        let mut s: HashMap<String, bool> = HashMap::new();
        let check = |s: &HashMap<String, bool>, kind, id: Option<&str>| {
            let get = |k: &str| s.get(k).copied();
            Filter { get: &get }.allows(kind, id)
        };
        assert!(check(&s, NotificationKind::TurnComplete, Some("a")));
        s.insert("notifications.muted.a".into(), true);
        assert!(!check(&s, NotificationKind::TurnComplete, Some("a")));
        assert!(check(&s, NotificationKind::TurnComplete, Some("b")));
        s.insert("notifications.turnComplete".into(), false);
        assert!(!check(&s, NotificationKind::TurnComplete, Some("b")));
        assert!(check(&s, NotificationKind::NeedsInput, Some("b")));
        s.insert("notifications.enabled".into(), false);
        assert!(!check(&s, NotificationKind::NeedsInput, None));
    }
}
