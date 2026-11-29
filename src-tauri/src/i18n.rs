//! Texts shown by the native side (notifications, tray menu) in the interface language (B.9).
//!
//! The interface resolves the language ("system" included) and stores the result under
//! [`RESOLVED_SETTING`], so the native side always matches what the user sees. Messages sent to
//! agents (e.g. queued-prompt framing) stay in English on purpose.

use crate::db::{Database, repo};

pub const RESOLVED_SETTING: &str = "appearance.languageResolved";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Fr,
}

impl Lang {
    pub fn parse(s: &str) -> Lang {
        if s == "fr" { Lang::Fr } else { Lang::En }
    }
}

pub fn lang(db: &Database) -> Lang {
    db.with(|c| repo::setting_get(c, RESOLVED_SETTING))
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(Lang::parse))
        .unwrap_or(Lang::En)
}

pub fn needs_input(l: Lang) -> &'static str {
    match l {
        Lang::En => "The agent needs your input",
        Lang::Fr => "L’agent attend votre réponse",
    }
}

pub fn task_complete(l: Lang) -> &'static str {
    match l {
        Lang::En => "Task complete",
        Lang::Fr => "Tâche terminée",
    }
}

pub fn turn_failed(l: Lang) -> &'static str {
    match l {
        Lang::En => "The turn failed",
        Lang::Fr => "Le tour a échoué",
    }
}

pub fn exited_with_code(l: Lang, code: i64) -> String {
    match l {
        Lang::En => format!("The process exited with code {code}"),
        Lang::Fr => format!("Le processus s’est arrêté avec le code {code}"),
    }
}

pub fn session_ended(l: Lang) -> &'static str {
    match l {
        Lang::En => "Session ended",
        Lang::Fr => "Session terminée",
    }
}

pub fn ceiling_title(l: Lang) -> &'static str {
    match l {
        Lang::En => "Usage ceiling reached",
        Lang::Fr => "Plafond de consommation atteint",
    }
}

pub fn ceiling_body(l: Lang, pct: f64, until: &str) -> String {
    match l {
        Lang::En => {
            format!("{pct:.0}% of a usage window used. Queued prompts are paused until {until}.")
        }
        Lang::Fr => format!(
            "{pct:.0} % d’une fenêtre de consommation utilisés. Les prompts en attente sont suspendus jusqu’à {until}."
        ),
    }
}

pub fn scheduled_title(l: Lang) -> &'static str {
    match l {
        Lang::En => "Scheduled prompt ready",
        Lang::Fr => "Prompt programmé prêt",
    }
}

pub fn scheduled_body(l: Lang, body: &str) -> String {
    match l {
        Lang::En => format!("Added to the queue: {body}"),
        Lang::Fr => format!("Ajouté à la file : {body}"),
    }
}

pub fn tray_show(l: Lang) -> &'static str {
    match l {
        Lang::En => "Show DevCorePilot",
        Lang::Fr => "Afficher DevCorePilot",
    }
}

pub fn tray_quit(l: Lang) -> &'static str {
    match l {
        Lang::En => "Quit…",
        Lang::Fr => "Quitter…",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_resolved_interface_language() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(lang(&db), Lang::En);
        db.with(|c| repo::setting_set(c, RESOLVED_SETTING, &serde_json::json!("fr")))
            .unwrap();
        assert_eq!(lang(&db), Lang::Fr);
        assert_eq!(task_complete(lang(&db)), "Tâche terminée");
        assert_eq!(
            ceiling_body(Lang::Fr, 92.4, "16:10"),
            "92 % d’une fenêtre de consommation utilisés. Les prompts en attente sont suspendus jusqu’à 16:10."
        );
    }
}
