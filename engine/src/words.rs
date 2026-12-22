//! Which mails hold a word that starts like this? Asked again at every key, so it has to be done within one picture of the screen.
//!
//! Sorted files that never change once written, plus the newest mails in memory. A file has the words in order and one list of mails
//! for each. Everything here can be made again from the store. On 230,000 mails this was ten times as fast as Tantivy and twenty times
//! as fast as SQLite's FTS5 (22 December 2026, see the plan), with the same results.
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use memmap2::Mmap;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::bits::Bits;
use crate::hash::Quick;

/// The parts of a mail, one bit each.
pub const FROM: u8 = 1;
pub const TO: u8 = 2;
pub const SUBJECT: u8 = 4;
pub const BODY: u8 = 8;
pub const ANYWHERE: u8 = 15;

/// So much of the newest mail stays in memory, in bytes, before it becomes a file.
const FULL: usize = 32 << 20;
/// Longer words are cut. Nobody types more, and such "words" are codes and addresses.
const LONGEST: usize = 40;

/// Calls `each` with every word, in small letters and without accents. Chinese and Japanese have no spaces: there every sign is a word.
pub fn split(text: &str, mut each: impl FnMut(&str)) {
    let mut word = String::new();
    let mut end = |word: &mut String| {
        if !word.is_empty() {
            each(&word[..word.floor_char_boundary(LONGEST)]);
            word.clear();
        }
    };
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            word.push(c.to_ascii_lowercase());
        } else if c.is_ascii() {
            end(&mut word);
        } else if matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}') {
            end(&mut word);
            word.push(c);
            end(&mut word);
        } else if is_combining_mark(c) {
            // Belongs to the letter before it.
        } else if c.is_alphanumeric() {
            word.extend(c.nfkd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase));
        } else {
            end(&mut word);
        }
    }
    end(&mut word);
}

/// Where words of `text` begin with one of `marks`: from and to, counted in the UTF-16 units that Apple's text drawing uses.
pub fn marked(text: &str, marks: &[String]) -> Vec<(usize, usize)> {
    let (mut found, mut at, mut start, mut open) = (vec![], 0, 0, true);
    // For each mark, what is left to match in this word.
    let mut left: Vec<Option<&str>> = vec![None; marks.len()];
    let mut one = String::new();
    for c in text.chars() {
        one.clear();
        split(c.encode_utf8(&mut [0; 4]), |word| one.push_str(word));
        if one.is_empty() && !is_combining_mark(c) {
            open = true;
        } else if !one.is_empty() {
            if open || !c.is_alphanumeric() {
                (start, open) = (at, false);
                left = marks.iter().map(|mark| Some(mark.as_str())).collect();
            }
            for rest in &mut left {
                *rest = rest.and_then(|rest| rest.strip_prefix(one.as_str()));
                if *rest == Some("") {
                    found.push((start, at + c.len_utf16()));
                    *rest = None;
                }
            }
        }
        at += c.len_utf16();
    }
    found
}

/// The newest mails. An entry is the number of a mail and four bits for its parts.
#[derive(Default)]
struct Fresh {
    lists: HashMap<Box<str>, Vec<u32>, Quick>,
    mails: Vec<u32>,
    size: usize,
}

impl Fresh {
    fn add(&mut self, mail: u32, part: u8, text: &str) {
        split(text, |word| {
            if !self.lists.contains_key(word) {
                self.lists.insert(word.into(), vec![]);
                self.size += 64 + word.len();
            }
            let list = self.lists.get_mut(word).expect("it was put there");
            match list.last_mut() {
                Some(last) if *last >> 4 == mail => *last |= u32::from(part),
                _ => {
                    list.push(mail << 4 | u32::from(part));
                    self.size += 6;
                }
            }
        });
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let mut words: Vec<_> = self.lists.iter().collect();
        words.sort_unstable();
        let mut out = Writer::new(path)?;
        for (word, list) in words {
            let mut list = list.clone();
            // Mails come in any order, and the same one may come twice after a crash.
            list.sort_unstable();
            out.list(word.as_bytes(), list.into_iter())?;
        }
        out.close()
    }
}

/// lists | words | where each word starts | where each list starts | number of words, bytes of words, bytes of lists, mark
struct Writer {
    out: BufWriter<File>,
    path: PathBuf,
    words: Vec<u8>,
    word_at: Vec<u8>,
    list_at: Vec<u8>,
    at: usize,
    list: Vec<u8>,
}

const MARK: &[u8; 4] = b"wrd1";
const FOOT: usize = 16;

fn small(n: usize) -> io::Result<[u8; 4]> {
    u32::try_from(n).map(u32::to_le_bytes).map_err(|_| io::Error::other("a word file may not pass 4 GB"))
}

impl Writer {
    fn new(path: &Path) -> io::Result<Self> {
        let out = BufWriter::with_capacity(1 << 20, File::create(path.with_extension("part"))?);
        Ok(Self { out, path: path.into(), words: vec![], word_at: vec![], list_at: vec![], at: 0, list: vec![] })
    }

    /// Words must come in rising order, and so must the entries. Entries of the same mail become one.
    fn list(&mut self, word: &[u8], entries: impl Iterator<Item = u32>) -> io::Result<()> {
        self.list.clear();
        let mut entries = entries.peekable();
        let mut before = 0;
        while let Some(mut entry) = entries.next() {
            while let Some(same) = entries.next_if(|next| next >> 4 == entry >> 4) {
                entry |= same;
            }
            let mut n = entry - (before << 4);
            before = entry >> 4;
            while n >= 128 {
                self.list.push(n as u8 | 128);
                n >>= 7;
            }
            self.list.push(n as u8);
        }
        self.word_at.extend(small(self.words.len())?);
        self.list_at.extend(small(self.at)?);
        self.words.extend(word);
        self.at += self.list.len();
        self.out.write_all(&self.list)
    }

    fn close(mut self) -> io::Result<()> {
        let count = self.word_at.len() / 4;
        self.word_at.extend(small(self.words.len())?);
        self.list_at.extend(small(self.at)?);
        for part in [&self.words, &self.word_at, &self.list_at] {
            self.out.write_all(part)?;
        }
        for n in [count, self.words.len(), self.at] {
            self.out.write_all(&small(n)?)?;
        }
        self.out.write_all(MARK)?;
        self.out.into_inner()?.sync_all()?;
        fs::rename(self.path.with_extension("part"), &self.path)
    }
}

struct Segment {
    map: Mmap,
    path: PathBuf,
    /// The first and last of the numbered files that went into this one.
    span: (u32, u32),
    count: usize,
    words: usize,
    word_at: usize,
    list_at: usize,
}

impl Segment {
    fn open(path: PathBuf, span: (u32, u32)) -> io::Result<Self> {
        // SAFETY: only this program writes the file, and never again once it has this name.
        let map = unsafe { Mmap::map(&File::open(&path)?)? };
        let broken = || io::Error::other("this word file is damaged");
        let foot = map.len().checked_sub(FOOT).map(|at| &map[at..]).filter(|foot| foot.ends_with(MARK)).ok_or_else(broken)?;
        let [count, words, lists] = [0, 4, 8].map(|at| u32::from_le_bytes(foot[at..at + 4].try_into().expect("four bytes")) as usize);
        if map.len() != lists + words + 8 * (count + 1) + FOOT {
            return Err(broken());
        }
        let word_at = lists + words;
        Ok(Self { words: lists, word_at, list_at: word_at + 4 * (count + 1), map, path, span, count })
    }

    fn number(&self, table: usize, n: usize) -> usize {
        let at = table + 4 * n;
        u32::from_le_bytes(self.map[at..at + 4].try_into().expect("four bytes")) as usize
    }

    fn word(&self, n: usize) -> &[u8] {
        &self.map[self.words + self.number(self.word_at, n)..self.words + self.number(self.word_at, n + 1)]
    }

    fn list(&self, n: usize) -> Entries<'_> {
        Entries { bytes: &self.map[self.number(self.list_at, n)..self.number(self.list_at, n + 1)], mail: 0 }
    }

    /// The first word from `from` on for which `before` no longer holds.
    fn seek(&self, from: usize, before: impl Fn(&[u8]) -> bool) -> usize {
        let (mut low, mut high) = (from, self.count);
        while low < high {
            let middle = low.midpoint(high);
            if before(self.word(middle)) { low = middle + 1 } else { high = middle }
        }
        low
    }
}

/// Each entry is stored as its distance from the start of the mail before it, seven bits to a byte.
struct Entries<'a> {
    bytes: &'a [u8],
    mail: u32,
}

impl Iterator for Entries<'_> {
    type Item = u32;

    #[inline]
    fn next(&mut self) -> Option<u32> {
        let (mut n, mut shift) = (0, 0);
        loop {
            let (&byte, rest) = self.bytes.split_first()?;
            self.bytes = rest;
            n |= u32::from(byte & 127) << shift;
            if byte < 128 {
                break;
            }
            shift = (shift + 7).min(28);
        }
        let entry = (self.mail << 4).wrapping_add(n);
        self.mail = entry >> 4;
        Some(entry)
    }
}

fn merge(parts: &[Arc<Segment>], path: &Path) -> io::Result<()> {
    let mut out = Writer::new(path)?;
    let mut at = vec![0; parts.len()];
    while let Some(word) = parts.iter().zip(&at).filter(|(part, n)| **n < part.count).map(|(part, n)| part.word(*n)).min() {
        let mut entries = vec![];
        for (part, n) in parts.iter().zip(&mut at) {
            if *n < part.count && part.word(*n) == word {
                entries.extend(part.list(*n));
                *n += 1;
            }
        }
        entries.sort();
        out.list(word, entries.into_iter())?;
    }
    out.close()
}

#[derive(Default)]
struct State {
    files: Vec<Arc<Segment>>,
    /// Being written to a file right now. It stays here so that a search meanwhile still finds it.
    closing: Arc<Fresh>,
    fresh: Fresh,
    next: u32,
}

/// Can be searched from one thread while another one adds mail.
pub struct Words {
    dir: PathBuf,
    state: RwLock<State>,
    writing: Mutex<()>,
}

impl Words {
    pub fn open(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let mut files = vec![];
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            let span = name.strip_suffix(".words").and_then(|n| n.split_once('-')).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
            match span {
                Some(span) => files.push(Segment::open(path, span)?),
                None if name.ends_with(".part") => fs::remove_file(path)?,
                None => {}
            }
        }
        // A crash between writing a joined file and removing its parts leaves both.
        files.sort_by_key(|f| (f.span.0, u32::MAX - f.span.1));
        let (mut kept, mut end) = (vec![], None);
        for file in files {
            if end.is_some_and(|end| file.span.1 <= end) {
                fs::remove_file(&file.path)?;
            } else {
                end = Some(file.span.1);
                kept.push(Arc::new(file));
            }
        }
        let state = State { files: kept, next: end.map_or(0, |end| end + 1), ..State::default() };
        Ok(Self { dir: dir.into(), state: RwLock::new(state), writing: Mutex::default() })
    }

    /// Adds parts of one mail. They count as kept only once `flush` returns their number. Adding the same again does no harm.
    pub fn add(&self, mail: u32, parts: &[(u8, &str)]) {
        let mut state = self.state.write().expect("no thread panics while it holds this");
        state.fresh.mails.push(mail);
        for (part, text) in parts {
            state.fresh.add(mail, *part, text);
        }
    }

    pub fn is_full(&self) -> bool {
        self.state.read().expect("no thread panics while it holds this").fresh.size > FULL
    }

    /// Writes the newest mails to a file, joins files of about the same size, and returns the mails that are now safely on disk.
    pub fn flush(&self) -> io::Result<Vec<u32>> {
        let _one_at_a_time = self.writing.lock().expect("no thread panics while it holds this");
        let state = || self.state.write().expect("no thread panics while it holds this");
        let (closing, n) = {
            let mut state = state();
            if state.closing.mails.is_empty() {
                state.closing = Arc::new(std::mem::take(&mut state.fresh));
            }
            (state.closing.clone(), state.next)
        };
        if closing.mails.is_empty() {
            return Ok(vec![]);
        }
        let path = self.dir.join(format!("{n}-{n}.words"));
        closing.write(&path)?;
        let file = Arc::new(Segment::open(path, (n, n))?);
        let files = {
            let mut state = state();
            state.files.push(file);
            state.closing = Arc::default();
            state.next = n + 1;
            state.files.clone()
        };
        // Joining only files of about the same size keeps their number small and rewrites each mail just a few times.
        let (mut from, mut size) = (files.len() - 1, files[files.len() - 1].map.len());
        while from > 0 && files[from - 1].map.len() < 2 * size {
            from -= 1;
            size += files[from].map.len();
        }
        if from + 1 < files.len() {
            let span = (files[from].span.0, n);
            let path = self.dir.join(format!("{}-{}.words", span.0, span.1));
            merge(&files[from..], &path)?;
            let joined = Arc::new(Segment::open(path, span)?);
            state().files.splice(from.., [joined]);
            for old in &files[from..] {
                fs::remove_file(&old.path)?;
            }
        }
        Ok(closing.mails.clone())
    }

    /// Marks every mail with a word that is `word`, or only starts like it, in one of `parts`.
    pub fn find(&self, word: &str, whole: bool, parts: u8, found: &mut Bits) {
        let word = &word[..word.floor_char_boundary(LONGEST)];
        let mut mark = |entry: u32| {
            if entry & u32::from(parts) != 0 {
                found.set(entry >> 4);
            }
        };
        let (files, closing) = {
            let state = self.state.read().expect("no thread panics while it holds this");
            state.fresh.find(word, whole, &mut mark);
            (state.files.clone(), state.closing.clone())
        };
        closing.find(word, whole, &mut mark);
        for file in files {
            let first = file.seek(0, |w| w < word.as_bytes());
            let end = if whole { file.seek(first, |w| w == word.as_bytes()) } else { file.seek(first, |w| w.starts_with(word.as_bytes())) };
            for n in first..end {
                file.list(n).for_each(&mut mark);
            }
        }
    }
}

impl Fresh {
    fn find(&self, word: &str, whole: bool, mark: &mut impl FnMut(u32)) {
        if whole {
            self.lists.get(word).into_iter().flatten().copied().for_each(mark);
        } else {
            self.lists.iter().filter(|(w, _)| w.starts_with(word)).flat_map(|(_, list)| list).copied().for_each(mark);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> Vec<String> {
        let mut words = vec![];
        split(text, |w| words.push(w.into()));
        words
    }

    #[test]
    fn splits_like_a_person_reads() {
        assert_eq!(list("Re: Invoice-0231, café Ångström <budi.s@contoh.example>"), ["re", "invoice", "0231", "cafe", "angstrom", "budi", "s", "contoh", "example"]);
        assert_eq!(list("價格 ok 价格表"), ["價", "格", "ok", "价", "格", "表"]);
        assert_eq!(list("cafe\u{301} ﬁnal"), ["cafe", "final"]);
        assert_eq!(list(&"x".repeat(99))[0].len(), LONGEST);
    }

    /// Random mails added in random order, some twice, flushed and reopened at random moments, against a plain look at every text.
    #[test]
    fn finds_what_a_plain_look_finds() {
        let dir = std::env::temp_dir().join(format!("words-{}", std::process::id()));
        for seed in 0..20 {
            let _ = fs::remove_dir_all(&dir);
            let mut state = seed * 7919 + 1;
            let mut random = |n: usize| {
                state = (state as u64).wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407) as usize;
                (state >> 33) % n
            };
            let mut words = Words::open(&dir).unwrap();
            let mut mails: Vec<Option<[String; 2]>> = vec![None; 400];
            let mut kept = std::collections::HashSet::new();
            for _ in 0..600 {
                let mail = random(400);
                let text = mails[mail].get_or_insert_with(|| {
                    [2, 12].map(|n| (0..1 + random(n)).map(|_| "abcde"[..].chars().cycle().skip(random(5)).step_by(1 + random(3)).take(1 + random(4)).collect::<String>()).collect::<Vec<_>>().join(" "))
                });
                words.add(mail as u32, &[(SUBJECT, &text[0]), (BODY, &text[1])]);
                if random(25) == 0 {
                    kept.extend(words.flush().unwrap());
                    if random(3) == 0 {
                        // A crash loses what was not flushed. The store then hands those mails over again.
                        words = Words::open(&dir).unwrap();
                    }
                    for n in (0..400).filter(|n| mails[*n].is_some() && !kept.contains(&(*n as u32))) {
                        let text = mails[n].as_ref().unwrap();
                        words.add(n as u32, &[(SUBJECT, &text[0]), (BODY, &text[1])]);
                    }
                }
            }
            for word in ["a", "ab", "abc", "bd", "c", "ca", "e", "eb", "zz", "abcd"] {
                for (whole, parts) in [(false, ANYWHERE), (true, ANYWHERE), (false, SUBJECT), (true, BODY)] {
                    let (mut found, mut real) = (Bits::new(400), Bits::new(400));
                    words.find(word, whole, parts, &mut found);
                    for (n, text) in mails.iter().enumerate() {
                        let Some(text) = text else { continue };
                        let hit = |bit: u8, text: &str| parts & bit != 0 && text.split(' ').any(|w| if whole { w == word } else { w.starts_with(word) });
                        if hit(SUBJECT, &text[0]) || hit(BODY, &text[1]) {
                            real.set(n as u32);
                        }
                    }
                    assert_eq!(found, real, "{word} whole {whole} parts {parts} seed {seed}");
                }
            }
            assert!(words.state.read().unwrap().files.len() < 9);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn marks_the_beginnings_of_words() {
        let find = |text: &str, marks: &[&str]| marked(text, &marks.iter().map(|m| m.to_string()).collect::<Vec<_>>());
        assert_eq!(find("Botol kaca, BOTOL-botolan", &["botol"]), [(0, 5), (12, 17), (18, 23)]);
        assert_eq!(find("😀 Café cafétéria", &["cafet", "ca"]), [(3, 5), (8, 10), (8, 13)]);
        assert!(find("rambotol", &["botol"]).is_empty());
        assert!(find("botol", &[]).is_empty());
    }

    #[test]
    fn a_crash_while_joining_files_leaves_nothing_behind() {
        let dir = std::env::temp_dir().join(format!("words-crash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let words = Words::open(&dir).unwrap();
        words.add(1, &[(BODY, "satu")]);
        words.flush().unwrap();
        fs::copy(dir.join("0-0.words"), dir.join("copy")).unwrap();
        words.add(2, &[(BODY, "dua")]);
        words.flush().unwrap();
        // The joined file is there, one of its parts still too, and a third file was only half written.
        fs::rename(dir.join("copy"), dir.join("0-0.words")).unwrap();
        fs::write(dir.join("2-2.part"), "half").unwrap();
        let words = Words::open(&dir).unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().map(|f| f.unwrap().file_name()).collect::<Vec<_>>(), ["0-1.words"]);
        assert_eq!(words.state.read().unwrap().next, 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_damaged_file_is_refused() {
        let dir = std::env::temp_dir().join(format!("words-bad-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("0-0.words"), b"nothing like a word file").unwrap();
        assert!(Words::open(&dir).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
