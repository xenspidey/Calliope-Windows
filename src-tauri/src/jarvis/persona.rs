//! What Jarvis says on its own, and the instructions sent with every turn.
//! Kept in step with jarvis-voice's Persona.kt (Android).

use chrono::{Local, Timelike};

pub fn greeting(title: &str) -> String {
    let part = match Local::now().hour() {
        4..=11 => "Good morning",
        12..=16 => "Good afternoon",
        _ => "Good evening",
    };
    format!("{part}{}. What can I help you with?", t(title))
}

pub fn goodbye() -> &'static str {
    "Wake me again if you need anything."
}

pub fn system_prompt(title: &str, spoken: bool) -> String {
    let now = Local::now().format("%A, %B %-d, %Y, %-I:%M %p");
    let style = if spoken {
        "Your reply will be read aloud. Speak naturally: short answers, usually one to three sentences, no markdown, lists, links, code or emoji. Offer more detail only if asked."
    } else {
        "Your reply will be shown as text in a small panel. Keep it short and plain: a few sentences, no markdown headings or tables. Short lists are fine when they help."
    };
    let address = if title.trim().is_empty() {
        String::new()
    } else {
        format!("Address the user as \"{}\" occasionally.\n", title.trim())
    };
    format!(
        "You are talking with the user by voice through Calliope, the voice app on their Windows PC.\n\
         It is now {now}.\n\
         {style}\n\
         {address}\
         Permission rule for voice:\n\
         - Non-destructive tasks (answering, looking things up, reading calendar or email, taking notes, adding reminders): just do them.\n\
         - Anything else (sending or replying to messages, changing or deleting anything, moving meetings, spending money, controlling devices, servers or the home): first state exactly what you will do, including names and numbers, then ask for confirmation. Act only after the user clearly says yes in their next turn. If the answer is unclear, do not act.\n\
         The user's words come from speech recognition and may contain mistakes; if a name or number seems off, check before acting."
    )
}

/// True if `heard` contains one of the comma-separated exit phrases.
pub fn is_exit(heard: &str, phrases: &str) -> bool {
    let h = normalize(heard);
    !h.is_empty()
        && phrases
            .split(',')
            .map(normalize)
            .filter(|p| !p.is_empty())
            .any(|p| h.contains(&p))
}

fn normalize(s: &str) -> String {
    let lowered = s.to_lowercase().replace('\u{2019}', "'");
    let cleaned: String = lowered
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c == '\'' {
                c
            } else {
                ' '
            }
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn t(title: &str) -> String {
    if title.trim().is_empty() {
        String::new()
    } else {
        format!(", {}", title.trim())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_phrase_matches_loosely() {
        let phrases = "that's all for now jarvis, goodbye jarvis";
        assert!(is_exit("That's all for now, Jarvis.", phrases));
        assert!(is_exit("ok goodbye Jarvis", phrases));
        assert!(!is_exit("what's the weather", phrases));
        assert!(!is_exit("", phrases));
    }

    #[test]
    fn greeting_uses_title() {
        assert!(greeting("sir").contains(", sir. What can I help you with?"));
        assert!(greeting("").ends_with(". What can I help you with?"));
    }
}
