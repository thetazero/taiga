//! The file that says who may join a server: an ID on each line, and whatever helps to know whose it is after that, like
//! their name. What's after a `#` at the start of a line is only a note. It's read again whenever it changes.

use crate::players::PlayerId;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use taiga_say::say;

/// Who's on it now. All copies are of the same one.
#[derive(Clone)]
pub(crate) struct Listed(Arc<RwLock<HashSet<PlayerId>>>);

impl Listed {
    pub fn has(&self, id: PlayerId) -> bool {
        self.0.read().is_ok_and(|all| all.contains(&id))
    }
}

pub(crate) struct Whitelist {
    file: PathBuf,
    /// What it said when it was last taken in.
    text: String,
    /// What it said the last time, if that's something else.
    unsure: Option<String>,
    pub listed: Listed,
}

impl Whitelist {
    pub fn open(file: PathBuf) -> Result<Self, String> {
        let text = read(&file).map_err(|error| format!("couldn't read the whitelist {}: {error}", file.display()))?;
        let listed = Listed(Arc::default());
        let mut list = Self { file, text: String::new(), unsure: None, listed };
        list.take_in(text);
        Ok(list)
    }

    /// Look whether it has changed. Returns whether it has. While it can't be read, it stays as it was.
    pub fn look(&mut self) -> bool {
        read(&self.file).is_ok_and(|text| self.hear(text))
    }

    /// It says this now. That only counts once it says the same twice, as some programs empty a file before they write to it,
    /// and everyone would be kicked.
    fn hear(&mut self, text: String) -> bool {
        if text == self.text {
            self.unsure = None;
            return false;
        }
        if self.unsure.as_ref() != Some(&text) {
            self.unsure = Some(text);
            return false;
        }
        self.take_in(text);
        true
    }

    fn take_in(&mut self, text: String) {
        let (all, unclear) = parse(&text);
        say!("On the whitelist: {}.", all.len());
        for line in unclear {
            say!("Line {line} of the whitelist doesn't start with an ID, so it lets nobody in.");
        }
        if let Ok(mut listed) = self.listed.0.write() {
            *listed = all;
        }
        (self.text, self.unsure) = (text, None);
    }
}

/// Names in it may be written in some other way, which doesn't matter.
fn read(file: &Path) -> std::io::Result<String> {
    std::fs::read(file).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// Who's on it, and which lines make no sense, from 1.
fn parse(text: &str) -> (HashSet<PlayerId>, Vec<usize>) {
    let (mut all, mut unclear) = (HashSet::new(), Vec::new());
    // Some editors on Windows put that at the start.
    for (n, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let Some(first) = line.split_whitespace().next().filter(|first| !first.starts_with('#')) else { continue };
        // Nobody can join by an old one.
        match first.parse::<PlayerId>().ok().filter(|id| !id.is_old()) {
            Some(id) => drop(all.insert(id)),
            None => unclear.push(n + 1),
        }
    }
    (all, unclear)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Key;

    #[test]
    fn each_line_is_an_id_and_a_name() {
        let [a, b, c] = [1, 2, 3].map(|n| Key::from_secret([n; 32]).id());
        let text =
            format!("\u{feff}{a} Zoë\r\n\n# {c}\n  {}\tBo the 2nd\nBo {c}\n1234 Old\n", b.to_string().to_uppercase());
        assert_eq!(parse(&text), (HashSet::from([a, b]), vec![5, 6]));
    }

    #[test]
    fn a_change_counts_once_it_stays() {
        let [a, b] = [1, 2].map(|n| Key::from_secret([n; 32]).id());
        let listed = Listed(Arc::default());
        let mut list = Whitelist { file: PathBuf::new(), text: String::new(), unsure: None, listed };
        list.take_in(a.to_string());
        let has = |list: &Whitelist| [a, b].map(|id| list.listed.has(id));
        assert_eq!(has(&list), [true, false]);
        // It's emptied, and then written.
        assert!(!list.hear(String::new()) && !list.hear(b.to_string()));
        assert_eq!(has(&list), [true, false]);
        assert!(list.hear(b.to_string()) && !list.hear(b.to_string()));
        assert_eq!(has(&list), [false, true]);
        // There's nothing there to read.
        assert!(!list.look());
        assert_eq!(has(&list), [false, true]);
    }
}
