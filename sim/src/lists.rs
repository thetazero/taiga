//! The files that say who may do what on a server: its whitelist, its ops, and who's banned. There's an ID on each line, and
//! whatever helps to know whose it is after that, like their name. What's after a `#` at the start of a line is only a note.
//! They're read again whenever they change, and the last two are also written to by commands: see `ops`.

use crate::players::PlayerId;
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use taiga_say::say;

/// Some editors on Windows put that at the start.
const MARK: &[u8] = "\u{feff}".as_bytes();

/// Where the ops are of a server that runs the world in this file.
pub fn ops_file(world: &Path) -> PathBuf {
    world.with_extension("ops.txt")
}

/// Where those are who are banned from it.
pub fn banned_file(world: &Path) -> PathBuf {
    world.with_extension("banned.txt")
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    Whitelist,
    Ops,
    Banned,
}

impl Kind {
    /// What the log says before how many there are.
    fn name(self) -> &'static str {
        match self {
            Self::Whitelist => "On the whitelist",
            Self::Ops => "Ops",
            Self::Banned => "Banned",
        }
    }

    /// What a new file says. None if it has to be there: without a whitelist that was asked for, anyone could join.
    fn new_text(self) -> Option<&'static str> {
        match self {
            Self::Whitelist => None,
            Self::Ops => Some(
                "# Ops: they have cheats, and can kick, ban and op others. An ID on each line, then the name. Changes work at once.\n",
            ),
            Self::Banned => Some("# Who can't join. An ID on each line, then the name. Changes work at once.\n"),
        }
    }
}

/// Who's on one now. All copies are of the same one.
#[derive(Clone, Default)]
pub(crate) struct Listed(Arc<RwLock<HashSet<PlayerId>>>);

impl Listed {
    pub fn has(&self, id: PlayerId) -> bool {
        self.0.read().is_ok_and(|all| all.contains(&id))
    }
}

/// One that several look at. All copies are of the same one.
#[derive(Clone)]
pub(crate) struct List {
    file: Arc<Mutex<ListFile>>,
    listed: Listed,
}

impl List {
    pub fn open(file: PathBuf, kind: Kind) -> Result<Self, String> {
        let wrong = |error: std::io::Error| format!("couldn't read {}: {error}", file.display());
        if let Some(text) = kind.new_text()
            && !file.try_exists().map_err(wrong)?
        {
            write(&file, text.as_bytes())?;
        }
        let text = lossy(&read(&file, kind).map_err(wrong)?);
        let mut list = ListFile { file, kind, text: String::new(), unsure: None, listed: Listed::default() };
        list.take_in(text);
        let listed = list.listed.clone();
        Ok(Self { file: Arc::new(Mutex::new(list)), listed })
    }

    pub fn has(&self, id: PlayerId) -> bool {
        self.listed.has(id)
    }

    fn file(&self) -> MutexGuard<'_, ListFile> {
        self.file.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Look whether it has changed. Returns whether it has. While it can't be read, it stays as it was.
    pub fn look(&self) -> bool {
        self.file().look()
    }

    /// Who's on it, and what it says after their ID.
    pub fn all(&self) -> Vec<(PlayerId, String)> {
        parse(&self.file().text).0
    }

    /// Put someone on it, in the file too.
    pub fn add(&self, id: PlayerId, name: &str) -> Result<(), String> {
        self.file().change(|text| with(text, id, name))
    }

    /// Take them off it.
    pub fn remove(&self, id: PlayerId) -> Result<(), String> {
        self.file().change(|text| without(text, id))
    }
}

struct ListFile {
    file: PathBuf,
    kind: Kind,
    /// What it said when it was last taken in.
    text: String,
    /// What it said the last time, if that's something else.
    unsure: Option<String>,
    listed: Listed,
}

impl ListFile {
    fn look(&mut self) -> bool {
        read(&self.file, self.kind).is_ok_and(|text| self.hear(lossy(&text)))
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

    /// Change what the file says now, which someone may have just edited.
    fn change(&mut self, change: impl FnOnce(&[u8]) -> Vec<u8>) -> Result<(), String> {
        let text = read(&self.file, self.kind).map_err(|error| format!("{}: {error}", self.file.display()))?;
        // Some programs empty a file before they write to it. All of it would be lost.
        if text.is_empty() && !self.text.is_empty() {
            return Err(format!("{} is being changed. Try again.", self.file.display()));
        }
        let text = change(&text);
        write(&self.file, &text)?;
        self.take_in(lossy(&text));
        Ok(())
    }

    fn take_in(&mut self, text: String) {
        let (all, unclear) = parse(&text);
        let all: HashSet<_> = all.into_iter().map(|(id, _)| id).collect();
        say!("{}: {}.", self.kind.name(), all.len());
        for line in unclear {
            say!("Line {line} of {} doesn't start with an ID, so it doesn't count.", self.file.display());
        }
        if let Ok(mut listed) = self.listed.0.write() {
            *listed = all;
        }
        (self.text, self.unsure) = (text, None);
    }
}

/// Without a file of a kind that needn't be there, nobody's on it.
fn read(file: &Path, kind: Kind) -> std::io::Result<Vec<u8>> {
    match std::fs::read(file) {
        Err(error) if error.kind() == ErrorKind::NotFound && kind.new_text().is_some() => Ok(Vec::new()),
        read => read,
    }
}

/// All at once, or half of it could be left.
fn write(file: &Path, text: &[u8]) -> Result<(), String> {
    let mut unfinished = file.as_os_str().to_owned();
    unfinished.push(".new");
    let folder = file.parent().map_or(Ok(()), std::fs::create_dir_all);
    let written = folder.and_then(|()| std::fs::write(&unfinished, text));
    written
        .and_then(|()| std::fs::rename(&unfinished, file))
        .map_err(|error| format!("couldn't write {}: {error}", file.display()))
}

/// Names in it may be written in some other way, which doesn't matter.
fn lossy(text: &[u8]) -> String {
    String::from_utf8_lossy(text).into_owned()
}

/// The ID that a line starts with, and what's after it. None if it's empty or a note, and an error if it makes no sense.
fn entry(line: &str) -> Option<Result<(PlayerId, &str), ()>> {
    let line = line.trim();
    let (first, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    if first.is_empty() || first.starts_with('#') {
        return None;
    }
    // Nobody can join by an old one.
    let id = first.parse::<PlayerId>().ok().filter(|id| !id.is_old());
    Some(id.map(|id| (id, rest.trim())).ok_or(()))
}

/// Who's on it, with what's after their ID, and which lines make no sense, from 1.
fn parse(text: &str) -> (Vec<(PlayerId, String)>, Vec<usize>) {
    let (mut all, mut unclear) = (Vec::new(), Vec::new());
    for (n, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        match entry(line) {
            Some(Ok((id, name))) => all.push((id, name.into())),
            Some(Err(())) => unclear.push(n + 1),
            None => {}
        }
    }
    (all, unclear)
}

/// The same text with someone at the end.
fn with(text: &[u8], id: PlayerId, name: &str) -> Vec<u8> {
    let end = if text.windows(2).any(|two| two == b"\r\n") { "\r\n" } else { "\n" };
    let mut text = text.to_vec();
    if text.last().is_some_and(|last| *last != b'\n') {
        text.extend(end.bytes());
    }
    text.extend(format!("{id} {name}").trim_end().bytes().chain(end.bytes()));
    text
}

/// The same text without the lines that someone's on. All else stays as it is, to the byte.
fn without(text: &[u8], id: PlayerId) -> Vec<u8> {
    let text = text.strip_prefix(MARK).unwrap_or(text);
    let is_theirs = |line: &&[u8]| matches!(entry(&lossy(line)), Some(Ok((on, _))) if on == id);
    text.split_inclusive(|b| *b == b'\n').filter(|line| !is_theirs(line)).flatten().copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Key;

    fn ids<const N: usize>(all: [u8; N]) -> [PlayerId; N] {
        all.map(|n| Key::from_secret([n; 32]).id())
    }

    #[test]
    fn each_line_is_an_id_and_a_name() {
        let [a, b, c] = ids([1, 2, 3]);
        let text =
            format!("\u{feff}{a} Zoë\r\n\n# {c}\n  {}\tBo the 2nd\nBo {c}\n1234 Old\n", b.to_string().to_uppercase());
        assert_eq!(parse(&text), (vec![(a, "Zoë".into()), (b, "Bo the 2nd".into())], vec![5, 6]));
    }

    #[test]
    fn a_change_counts_once_it_stays() {
        let [a, b] = ids([1, 2]);
        let file = PathBuf::new();
        let mut list =
            ListFile { file, kind: Kind::Whitelist, text: String::new(), unsure: None, listed: Listed::default() };
        list.take_in(a.to_string());
        let has = |list: &ListFile| [a, b].map(|id| list.listed.has(id));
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

    #[test]
    fn changes_keep_the_notes_and_everyone_else() {
        let [a, b] = ids([1, 2]);
        // Not all of it is UTF-8.
        let text = [format!("# Friends\r\n{a} Zo").as_bytes(), b"\xeb\r\n\r\n# Last"].concat();
        let both = with(&text, b, "Bo");
        assert_eq!(both, [&text[..], format!("\r\n{b} Bo\r\n").as_bytes()].concat());
        assert_eq!(without(&both, a), format!("# Friends\r\n\r\n# Last\r\n{b} Bo\r\n").as_bytes());
        assert_eq!(without(format!("\u{feff}{a}\n# {a}\n").as_bytes(), a), format!("# {a}\n").as_bytes());
        assert_eq!(with(b"", a, ""), format!("{a}\n").as_bytes());
    }

    #[test]
    fn a_new_file_only_has_a_note_and_commands_write_to_it() {
        let folder = std::env::temp_dir().join(format!("taiga-lists-{}", std::process::id()));
        let file = ops_file(&folder.join("v1.2.taiga"));
        assert_eq!(file, folder.join("v1.2.ops.txt"));
        assert!(List::open(file.clone(), Kind::Whitelist).is_err());
        let list = List::open(file.clone(), Kind::Ops).unwrap();
        let [a, b] = ids([1, 2]);
        // Someone just edited it.
        std::fs::write(&file, format!("# Mine\n{a} Zoë\n")).unwrap();
        list.add(b, "Bo").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("# Mine\n{a} Zoë\n{b} Bo\n"));
        assert!(list.has(a) && list.has(b) && !list.look());
        let text = std::fs::read(&file).unwrap();
        std::fs::write(&file, "").unwrap();
        assert!(list.remove(a).is_err() && std::fs::read(&file).unwrap().is_empty(), "it's being written");
        std::fs::write(&file, text).unwrap();
        list.remove(a).unwrap();
        assert!(!list.has(a) && list.all() == [(b, "Bo".into())]);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
