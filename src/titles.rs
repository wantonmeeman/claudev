//! Keeps the terminal tab titled "<icon> <number>, <name>" while Claude is running in it.
use crate::re;
use std::time::{Duration, Instant};

/// Keeps the tab title ours: drops the ones in Claude's output, and puts ours back now and then.
pub struct Titles {
    title: String,
    held: String,
    put_back: Option<Instant>,
}

impl Titles {
    pub fn new(title: String) -> Self {
        Self { title, held: String::new(), put_back: None }
    }

    pub fn filter(&mut self, data: &str) -> String {
        let mut data = std::mem::take(&mut self.held) + data;
        // a title cut off mid-way waits for the rest
        if let Ok(Some(cut)) = re!(r"\x1b(?:\](?:[012](?:;[^\x07\x1b]*\x1b?)?)?)?\z").find(&data) {
            let start = cut.start();
            self.held = data.split_off(start);
        }
        // "set the window title" sequences
        let title = re!(r"\x1b\][012];[^\x07\x1b]*(?:\x07|\x1b\\)");
        let renamed = title.is_match(&data).unwrap_or(false);
        let mut data = title.replace_all(&data, "").into_owned();
        let inside_sequence = re!(r"\x1b[^a-zA-Z\x07]*\z").is_match(&data).unwrap_or(false);
        let due = self.put_back.is_none_or(|at| at.elapsed() > Duration::from_secs(2));
        if renamed || !inside_sequence && due {
            self.put_back = Some(Instant::now());
            data += &self.title;
        }
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_titles_are_replaced_even_when_split() {
        let mut titles = Titles::new("<ours>".into());
        titles.put_back = Some(Instant::now() + Duration::from_secs(60)); // no periodic refresh here
        assert_eq!(titles.filter("a\x1b]0;Local mod"), "a");
        assert_eq!(titles.filter("el usage\x07b"), "b<ours>");
        assert_eq!(titles.filter("c\x1b]2;x\x1b"), "c");
        assert_eq!(titles.filter("\\d"), "d<ours>");
        assert_eq!(titles.filter("\x1b[31mred"), "\x1b[31mred");
    }
}
