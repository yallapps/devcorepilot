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

/// "Permission requested: Bash — npm test" (what the agent waits for; never answered for the user).
pub fn permission_requested(l: Lang, tool: &str, detail: Option<&str>) -> String {
    let head = match l {
        Lang::En => "Permission requested",
        Lang::Fr => "Autorisation demandée",
    };
    let sep = if l == Lang::Fr { " : " } else { ": " };
    match (tool.is_empty(), detail) {
        (true, _) => head.to_string(),
        (false, None) => format!("{head}{sep}{tool}"),
        (false, Some(d)) => format!("{head}{sep}{tool} — {d}"),
    }
}

pub fn context_high_body(l: Lang, pct: f64) -> String {
    match l {
        Lang::En => format!(
            "{pct:.0} % of the context is used: Claude will soon compact the conversation (/compact to do it now)."
        ),
        Lang::Fr => format!(
            "{pct:.0} % du contexte utilisés : Claude va bientôt compacter la conversation (/compact pour le faire maintenant)."
        ),
    }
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

    #[test]
    fn permission_requests_are_written_in_the_interface_language() {
        assert_eq!(
            permission_requested(Lang::En, "Bash", Some("npm test")),
            "Permission requested: Bash — npm test"
        );
        assert_eq!(
            permission_requested(Lang::Fr, "Edit", None),
            "Autorisation demandée : Edit"
        );
        assert_eq!(
            permission_requested(Lang::Fr, "", None),
            "Autorisation demandée"
        );
    }

    #[test]
    fn long_permission_details_are_shortened_on_one_line() {
        let long = "x".repeat(500);
        let ask = crate::providers::permission_ask(
            &serde_json::json!({"tool_name":"Bash","tool_input":{"command": long}}),
        )
        .unwrap();
        let d = ask.detail.unwrap();
        assert_eq!(d.chars().count(), crate::providers::PERMISSION_DETAIL_MAX);
        assert!(d.ends_with('…'));
        let none = crate::providers::permission_ask(
            &serde_json::json!({"tool_name":"mcp__x__y","tool_input":{"n":1}}),
        )
        .unwrap();
        assert_eq!((none.tool.as_str(), none.detail), ("mcp__x__y", None));
        assert!(crate::providers::permission_ask(&serde_json::json!({"tool_input":{}})).is_none());
    }

    #[test]
    fn permission_paths_inside_the_session_folder_are_relative() {
        use crate::providers::relative_detail;
        assert_eq!(
            relative_detail(r"C:\Dev\App\src\a.rs", r"C:\Dev\App"),
            r"src\a.rs"
        );
        assert_eq!(relative_detail("/home/u/app/a.rs", "/home/u/app/"), "a.rs");
        assert_eq!(
            relative_detail("/home/u/apple/a.rs", "/home/u/app"),
            "/home/u/apple/a.rs"
        );
        assert_eq!(relative_detail("npm test", "/home/u/app"), "npm test");
    }
}
