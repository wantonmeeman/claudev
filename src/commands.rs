//! What the spoken words mean: filler removal, "correction" and the voice controls.
use crate::re;
use fancy_regex::{Captures, Regex};

/// Hesitation sounds only. "am", "er" inside words, "uh-huh" and "5 mm" are left alone.
fn filler() -> &'static Regex {
    re!(r"(?i)(?<![\w-])(?:u+m+|u+h+m*|e+r+m*|a+h+|h+m+)(?![\w-])[,.…]*")
}

fn is_match(pattern: &Regex, text: &str) -> bool {
    pattern.is_match(text).unwrap_or(false)
}

fn captures<'t>(pattern: &Regex, text: &'t str) -> Option<Captures<'t>> {
    pattern.captures(text).ok().flatten()
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

pub fn remove_fillers(text: &str) -> String {
    let cleaned = filler().replace_all(text, "");
    if cleaned == text {
        return text.to_string();
    }
    let cleaned = re!(r"\s+").replace_all(&cleaned, " ");
    let cleaned = re!(r" (?=[,.;:!?])").replace_all(&cleaned, "");
    let cleaned = cleaned.trim_matches([' ', ',', '.', ';', ':']);
    if cleaned.is_empty() {
        return String::new();
    }
    let ends_sentence = |c: char| ".?!".contains(c);
    let mut out = capitalize(cleaned);
    if !cleaned.ends_with(ends_sentence) {
        out.extend(text.trim_end().chars().last().filter(|&c| ends_sentence(c)));
    }
    out
}

/// Drop everything up to the last spoken "correction". Returns what is left, and whether it was said.
pub fn correct(text: &str) -> (String, bool) {
    let word = re!(r"(?i)\bcorrection\b");
    match word.find_iter(text).filter_map(Result::ok).last() {
        None => (text.to_string(), false),
        Some(found) => {
            let rest = text[found.end()..].trim_start_matches([' ', ',', '.', ';', ':', '!', '?', '-']);
            (capitalize(rest.trim()), true)
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Command {
    Prompt(String),
    Interrupt,
    Switch(String),
    List,
}

/// Spoken controls; anything else is a prompt.
pub fn parse_command(text: &str) -> Command {
    let said = text.trim().trim_end_matches(['.', '!', '?']).trim();
    let lower = said.to_lowercase();
    if is_match(re!(r"^(stop|interrupt)( claude)?$"), &lower) {
        return Command::Interrupt;
    }
    if let Some(found) = captures(re!(r"^switch to (?:the )?(.+?)(?: terminal| session)?$"), &lower) {
        let name = &found[1];
        if name.split_whitespace().count() <= 4 {
            return Command::Switch(name.to_string());
        }
    }
    if is_match(re!(r"^(terminal|session) status$"), &lower) {
        return Command::List;
    }
    if let Some(found) = captures(re!(r"^slash ([a-z][\w-]*)[,.]?(?: (.+))?$"), &lower) {
        let parts: Vec<&str> = [found.get(1), found.get(2)].into_iter().flatten().map(|m| m.as_str()).collect();
        return Command::Prompt(format!("/{}", parts.join(" ")));
    }
    Command::Prompt(text.trim().to_string())
}

/// What to show as "You:": exactly what Claude receives. Voice controls are shown as spoken.
pub fn as_sent(text: &str) -> String {
    let (text, _) = correct(text);
    match parse_command(&text) {
        Command::Prompt(prompt) => prompt,
        _ => text,
    }
}

/// What was heard, cut into (text, kind) pieces so the client can highlight what was not sent.
/// Kind is "deleted", "filler" or "" for kept words. Empty if nothing was removed.
pub fn heard_parts(raw: &str) -> Vec<(String, &'static str)> {
    let mut parts = Vec::new();
    let mut rest = raw;
    if let Some(found) = captures(re!(r"(?is)^(.*\bcorrection\b[,.;:!?]*)"), raw) {
        parts.push((found[1].to_string(), "deleted"));
        rest = &raw[found[1].len()..];
    }
    let mut end = 0;
    for found in filler().find_iter(rest).filter_map(Result::ok) {
        parts.push((rest[end..found.start()].to_string(), ""));
        parts.push((found.as_str().to_string(), "filler"));
        end = found.end();
    }
    if parts.is_empty() {
        return parts;
    }
    parts.push((rest[end..].to_string(), ""));
    parts.retain(|(text, _)| !text.is_empty());
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt(text: &str) -> Command {
        Command::Prompt(text.to_string())
    }

    #[test]
    fn spoken_controls() {
        assert_eq!(parse_command("Switch to the My Project terminal."), Command::Switch("my project".into()));
        assert_eq!(parse_command("Terminal status."), Command::List);
        assert_eq!(parse_command("Slash compact."), prompt("/compact"));
        assert_eq!(parse_command("Command line tools are missing."), prompt("Command line tools are missing."));
        assert_eq!(parse_command("Slash model, opus."), prompt("/model opus"));
        assert_eq!(parse_command("Stop."), Command::Interrupt);
        for text in ["Stop the server.", "Switch to using a queue instead of the list we have now."] {
            assert_eq!(parse_command(text), prompt(text));
        }
    }

    #[test]
    fn correction_drops_everything_before_it() {
        assert_eq!(correct("Open the log. Correction, open the config."), ("Open the config.".into(), true));
        assert_eq!(correct("one correction two correction three"), ("Three".into(), true));
        assert_eq!(correct("Delete that file, correction."), (String::new(), true));
        assert_eq!(correct("Fix the corrections list."), ("Fix the corrections list.".into(), false));
    }

    #[test]
    fn hesitations_are_removed_and_real_words_stay() {
        assert_eq!(remove_fillers("Um, open the, uh, log."), "Open the, log.");
        assert_eq!(remove_fillers("How do I get this uh updated version?"), "How do I get this updated version?");
        assert_eq!(remove_fillers("Umm... hmm."), "");
        assert_eq!(remove_fillers("Um slash compact."), "Slash compact.");
        for text in ["I am sure.", "Uh-huh, do it.", "The server error is 5 mm wide.", "ls -a"] {
            assert_eq!(remove_fillers(text), text);
        }
    }

    #[test]
    fn you_line_is_what_claude_gets() {
        assert_eq!(as_sent("Open the log. Correction, open the config."), "Open the config.");
        assert_eq!(as_sent("Slash compact."), "/compact");
        assert_eq!(as_sent("Delete that, correction."), "");
        assert_eq!(as_sent("Stop."), "Stop.");
    }

    #[test]
    fn removed_pieces_are_marked() {
        let parts = heard_parts("No. Correction, open the uh log.");
        let parts: Vec<(&str, &str)> = parts.iter().map(|(t, k)| (t.as_str(), *k)).collect();
        assert_eq!(parts, [("No. Correction,", "deleted"), (" open the ", ""), ("uh", "filler"), (" log.", "")]);
        assert!(heard_parts("Open the log.").is_empty());
    }
}
