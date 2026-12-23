//! The language of IMAP: commands go out one at a time, and what the service says to them comes back as values.
use std::collections::HashSet;
use std::io::{self, ErrorKind};
use std::sync::Arc;

use rustls::ClientConfig;

use super::wire::Wire;
use super::{Guard, Host, Secret, TURNED_AWAY};
use crate::mime::pack;

#[derive(Debug)]
pub enum Trouble {
    /// The service was never reached, so nothing has happened there.
    Away(String),
    /// The connection broke. Anything may have happened.
    Lost(String),
    /// The service said no to this one command, in its own words.
    No(String),
    /// It does not take the password or the key.
    Refused(String),
}

pub type Result<T> = std::result::Result<T, Trouble>;

impl From<io::Error> for Trouble {
    fn from(trouble: io::Error) -> Self {
        Self::Lost(trouble.to_string())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Nil,
    Atom(String),
    Text(Vec<u8>),
    List(Vec<Self>),
}

impl Value {
    pub fn text(&self) -> String {
        match self {
            Self::Atom(text) => text.clone(),
            Self::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            Self::Nil | Self::List(_) => String::new(),
        }
    }

    pub fn list(&self) -> &[Self] {
        if let Self::List(all) = self { all } else { &[] }
    }

    pub fn number(&self) -> Option<u64> {
        if let Self::Atom(text) = self { text.parse().ok() } else { None }
    }
}

/// What the service says besides the answer itself.
#[derive(Debug)]
pub enum Told {
    Exists(u32),
    Gone(u32),
    /// About the mail at this place in the folder.
    Mail(u32, Vec<(String, Value)>),
    /// Numbers of mails that a search found.
    Found(Vec<(u32, u32)>),
    /// Numbers of mails that are no longer there.
    Vanished(Vec<(u32, u32)>),
    /// What it is like, what stands between its names, and its name as the service writes it.
    Folder(Vec<String>, String, String),
    Status(String, Vec<(String, u64)>),
    /// What stands before the names of the person's own folders, and before those that belong to others.
    Space(String, Vec<String>),
    /// A word in square brackets with what follows it.
    Note(String),
    Bye(String),
}

pub struct Talk {
    wire: Wire,
    number: u32,
    /// What the service is able to do, in capitals.
    pub can: HashSet<String>,
}

/// Text that goes into a command. The names of folders are plain letters by then.
pub fn quote(text: &str) -> String {
    let safe: String = text.chars().filter(|letter| !matches!(letter, '\r' | '\n' | '\0')).collect();
    format!("\"{}\"", safe.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Numbers as IMAP writes them: `1:4,7`. They must be in order.
pub fn numbers(all: impl IntoIterator<Item = u32>) -> String {
    let mut runs: Vec<(u32, u32)> = vec![];
    for one in all {
        match runs.last_mut() {
            Some(run) if run.1 + 1 == one => run.1 = one,
            _ => runs.push((one, one)),
        }
    }
    runs.iter().map(|(from, to)| if from == to { from.to_string() } else { format!("{from}:{to}") }).collect::<Vec<_>>().join(",")
}

pub fn runs(text: &str) -> Vec<(u32, u32)> {
    text.split(',').filter_map(|run| {
        let (from, to) = run.split_once(':').unwrap_or((run, run));
        let (from, to) = (from.parse().ok()?, to.parse().ok()?);
        Some(if from <= to { (from, to) } else { (to, from) })
    }).collect()
}

impl Talk {
    /// Knocks, locks the door, and shows the key.
    pub fn open(host: &Host, user: &str, secret: &Secret, config: &Arc<ClientConfig>) -> Result<Self> {
        let away = |trouble: io::Error| Trouble::Away(trouble.to_string());
        let mut wire = Wire::open(&host.name, host.port).map_err(away)?;
        if host.guard == Guard::Tls {
            wire.secure(&host.name, config).map_err(away)?;
        }
        let mut this = Self { wire, number: 0, can: HashSet::new() };
        let hello = this.wire.line().map_err(away)?;
        let hello = String::from_utf8_lossy(&hello).into_owned();
        if !hello.starts_with("* OK") && !hello.starts_with("* PREAUTH") {
            // Before the lock anybody on the way may have written this, so the person never gets to read it.
            return Err(Trouble::Away(if this.wire.is_private() { hello } else { TURNED_AWAY.into() }));
        }
        if hello.starts_with("* PREAUTH") && !host.is_here() {
            // Who is let in without a key cannot lock the door any more, and that is what somebody in between would want.
            return Err(Trouble::Away(TURNED_AWAY.into()));
        }
        if host.guard == Guard::Start {
            this.run("STARTTLS", &mut |_| ()).map_err(|_| Trouble::Away("no private connection".into()))?;
            this.wire.secure(&host.name, config).map_err(away)?;
        }
        if !this.wire.is_private() && !host.is_here() {
            return Err(Trouble::Away("no private connection".into()));
        }
        this.ask_can()?;
        if hello.starts_with("* OK") {
            this.enter(user, secret)?;
            this.ask_can()?;
        }
        if this.can.contains("ENABLE") {
            for what in ["QRESYNC", "CONDSTORE"] {
                if this.can.contains(what) {
                    this.run(&format!("ENABLE {what}"), &mut |_| ())?;
                    break;
                }
            }
        }
        if this.can.contains("ID") {
            // Some services let nobody in who does not say who they are.
            let _ = this.run("ID (\"name\" \"Mailwoot\")", &mut |_| ());
        }
        Ok(this)
    }

    fn ask_can(&mut self) -> Result<()> {
        self.can.clear();
        self.run("CAPABILITY", &mut |_| ()).map(drop)
    }

    pub fn able(&self, what: &str) -> bool {
        self.can.contains(what)
    }

    fn enter(&mut self, user: &str, secret: &Secret) -> Result<()> {
        let answer = match secret {
            Secret::Token(token) => self.proof("XOAUTH2", &pack(format!("user={user}\x01auth=Bearer {token}\x01\x01").as_bytes())),
            Secret::Word(word) if self.able("AUTH=PLAIN") => self.proof("PLAIN", &pack(format!("\0{user}\0{word}").as_bytes())),
            Secret::Word(word) => self.run(&format!("LOGIN {} {}", quote(user), quote(word)), &mut |_| ()).map(drop),
        };
        match answer {
            // The service is busy or being repaired, and the key may be a good one.
            Err(Trouble::No(why)) if ["[UNAVAILABLE", "[INUSE", "[LIMIT", "[SERVERBUG", "[CONTACTADMIN"].iter().any(|code| why.contains(code)) => Err(Trouble::Away(why)),
            Err(Trouble::No(why)) => Err(Trouble::Refused(why)),
            answer => answer,
        }
    }

    fn proof(&mut self, how: &str, proof: &str) -> Result<()> {
        if self.able("SASL-IR") {
            return self.run(&format!("AUTHENTICATE {how} {proof}"), &mut |_| ()).map(drop);
        }
        self.long(&format!("AUTHENTICATE {how}"), &[proof.as_bytes()], &mut |_| ()).map(drop)
    }

    /// Runs a command, and gives the words that came with the yes.
    pub fn run(&mut self, command: &str, each: &mut dyn FnMut(Told)) -> Result<String> {
        self.number += 1;
        let tag = format!("m{}", self.number);
        self.wire.send(format!("{tag} {command}\r\n").as_bytes())?;
        self.hear(&tag, &[], each)
    }

    /// A command that ends with something long, which the service has to ask for. Of several pieces it asks for each.
    pub fn long(&mut self, command: &str, pieces: &[&[u8]], each: &mut dyn FnMut(Told)) -> Result<String> {
        self.number += 1;
        let tag = format!("m{}", self.number);
        self.wire.send(format!("{tag} {command}\r\n").as_bytes())?;
        self.hear(&tag, pieces, each)
    }

    /// Several commands at once, which takes one journey instead of one for each. Gives what the service said to each of them.
    pub fn many(&mut self, commands: &[String], each: &mut dyn FnMut(usize, Told)) -> Result<Vec<std::result::Result<String, String>>> {
        let mut said = vec![];
        for (n, some) in commands.chunks(32).enumerate() {
            let first = self.number + 1;
            let all: String = some.iter().zip(first..).map(|(command, number)| format!("m{number} {command}\r\n")).collect();
            self.number += some.len() as u32;
            self.wire.send(all.as_bytes())?;
            for (k, number) in (first..).take(some.len()).enumerate() {
                said.push(match self.hear(&format!("m{number}"), &[], &mut |told| each(n * 32 + k, told)) {
                    Ok(words) => Ok(words),
                    Err(Trouble::No(why)) => Err(why),
                    Err(trouble) => return Err(trouble),
                });
            }
        }
        Ok(said)
    }

    /// Puts a mail into a folder.
    pub fn append(&mut self, folder: &str, flags: &str, date: &str, mail: &[u8]) -> Result<String> {
        let date = if date.is_empty() { String::new() } else { format!(" \"{date}\"") };
        self.long(&format!("APPEND {} ({flags}){date} {{{}}}", quote(folder), mail.len()), &[mail], &mut |_| ())
    }

    fn hear(&mut self, tag: &str, mut pieces: &[&[u8]], each: &mut dyn FnMut(Told)) -> Result<String> {
        loop {
            let line = self.wire.line()?;
            if line.starts_with(b"+") {
                // After a no to a key, an empty line is what the service waits for.
                let (piece, rest) = pieces.split_first().map_or((&b""[..], &[][..]), |(piece, rest)| (*piece, rest));
                pieces = rest;
                self.wire.send(piece)?;
                if pieces.is_empty() {
                    self.wire.send(b"\r\n")?;
                }
                continue;
            }
            if let Some(end) = line.strip_prefix(tag.as_bytes()).and_then(|end| end.strip_prefix(b" ")) {
                let end = String::from_utf8_lossy(end).into_owned();
                let (word, why) = end.split_once(' ').unwrap_or((&end, ""));
                if let Some(can) = why.strip_prefix("[CAPABILITY ").and_then(|can| can.split(']').next()) {
                    self.can = can.split(' ').map(str::to_uppercase).collect();
                }
                return if word.eq_ignore_ascii_case("OK") { Ok(why.into()) } else { Err(Trouble::No(why.into())) };
            }
            if let Some(told) = self.told(line)? {
                if let Told::Bye(why) = &told
                    && tag != "bye"
                {
                    return Err(Trouble::Lost(why.clone()));
                }
                each(told);
            }
        }
    }

    /// Goes to sleep in the folder that is open. The service says when something changes there.
    pub fn doze(&mut self) -> Result<()> {
        self.number += 1;
        self.wire.send(format!("m{} IDLE\r\n", self.number).as_bytes())?;
        loop {
            let line = self.wire.line()?;
            if line.starts_with(b"+") {
                return Ok(());
            }
            if line.starts_with(format!("m{} ", self.number).as_bytes()) {
                return Err(Trouble::No(String::from_utf8_lossy(&line).into_owned()));
            }
        }
    }

    pub fn rouse(&mut self, each: &mut dyn FnMut(Told)) -> Result<()> {
        self.wire.send(b"DONE\r\n")?;
        let tag = format!("m{}", self.number);
        self.hear(&tag, &[], each).map(drop)
    }

    pub fn wire(&mut self) -> &mut Wire {
        &mut self.wire
    }

    /// One thing that the service says while nobody asked.
    pub fn overhear(&mut self) -> Result<Option<Told>> {
        let line = self.wire.line()?;
        self.told(line)
    }

    fn told(&mut self, line: Vec<u8>) -> Result<Option<Told>> {
        let Some(rest) = line.strip_prefix(b"* ") else { return Ok(None) };
        let head = String::from_utf8_lossy(&rest[..rest.len().min(12)]).to_uppercase();
        if let Some(word) = ["OK", "NO", "BAD", "BYE", "PREAUTH"].iter().find(|word| head.strip_prefix(**word).is_some_and(|end| end.is_empty() || end.starts_with(' '))) {
            let text = String::from_utf8_lossy(&rest[word.len()..]).trim().to_string();
            return Ok(match text.strip_prefix('[').and_then(|text| text.split_once(']')) {
                _ if *word == "BYE" => Some(Told::Bye(text)),
                Some((note, _)) => Some(Told::Note(note.into())),
                None => None,
            });
        }
        let values = self.values(rest.to_vec())?;
        let word = |n: usize| values.get(n).map(Value::text).unwrap_or_default().to_uppercase();
        let number = values.first().and_then(Value::number).map(|n| n as u32);
        let pairs = |list: &[Value]| list.chunks_exact(2).map(|two| (two[0].text().to_uppercase(), two[1].clone())).collect::<Vec<_>>();
        Ok(match (number, &*word(0), &*word(1)) {
            (Some(n), _, "EXISTS") => Some(Told::Exists(n)),
            (Some(n), _, "EXPUNGE") => Some(Told::Gone(n)),
            (Some(n), _, "FETCH") => values.get(2).map(|list| Told::Mail(n, pairs(list.list()))),
            (_, "CAPABILITY", _) => {
                self.can = values[1..].iter().map(|one| one.text().to_uppercase()).collect();
                None
            }
            (_, "SEARCH", _) => Some(Told::Found(values[1..].iter().filter_map(Value::number).map(|n| (n as u32, n as u32)).collect())),
            (_, "ESEARCH", _) => {
                let all = values.iter().position(|value| matches!(value, Value::Atom(word) if word.eq_ignore_ascii_case("ALL")));
                Some(Told::Found(all.and_then(|at| values.get(at + 1)).map(|list| runs(&list.text())).unwrap_or_default()))
            }
            (_, "VANISHED", _) => values.last().map(|list| Told::Vanished(runs(&list.text()))),
            (_, "LIST" | "XLIST", _) if values.len() >= 4 => Some(Told::Folder(values[1].list().iter().map(|one| one.text().to_lowercase()).collect(), values[2].text(), values[3].text())),
            (_, "NAMESPACE", _) => {
                let names = |n: usize| values.get(n).map(|list| list.list().iter().filter_map(|one| Some(one.list().first()?.text())).collect::<Vec<_>>()).unwrap_or_default();
                Some(Told::Space(names(1).into_iter().next().unwrap_or_default(), [names(2), names(3)].concat()))
            }
            (_, "STATUS", _) if values.len() >= 3 => Some(Told::Status(values[1].text(), pairs(values[2].list()).into_iter().filter_map(|(name, value)| Some((name, value.number()?))).collect())),
            _ => None,
        })
    }

    /// Takes a line apart. Where it ends with a count in braces, so many bytes and one more line belong to it.
    fn values(&mut self, mut line: Vec<u8>) -> Result<Vec<Value>> {
        let mut open: Vec<Vec<Value>> = vec![vec![]];
        let mut at = 0;
        loop {
            let Some(&byte) = line.get(at) else { break };
            match byte {
                b' ' => at += 1,
                b'(' => {
                    if open.len() > 60 {
                        return Err(io::Error::new(ErrorKind::InvalidData, "too deep").into());
                    }
                    open.push(vec![]);
                    at += 1;
                }
                b')' => {
                    let done = open.pop().unwrap_or_default();
                    match open.last_mut() {
                        Some(into) => into.push(Value::List(done)),
                        None => open.push(done),
                    }
                    at += 1;
                }
                b'"' => {
                    let mut text = vec![];
                    at += 1;
                    while let Some(&byte) = line.get(at) {
                        at += 1;
                        match byte {
                            b'"' => break,
                            b'\\' => {
                                text.extend(line.get(at));
                                at += 1;
                            }
                            byte => text.push(byte),
                        }
                    }
                    open.last_mut().expect("one is always open").push(Value::Text(text));
                }
                b'{' if line.ends_with(b"}") && let Some(count) = std::str::from_utf8(&line[at + 1..line.len() - 1]).ok().and_then(|count| count.trim_end_matches('+').parse().ok()) => {
                    let text = self.wire.take(count)?;
                    open.last_mut().expect("one is always open").push(Value::Text(text));
                    line = self.wire.line()?;
                    at = 0;
                }
                _ => {
                    let start = at;
                    // `BODY[HEADER.FIELDS (DATE)]<0>` is one word.
                    let mut deep = 0;
                    while let Some(&byte) = line.get(at) {
                        match byte {
                            b'[' => deep += 1,
                            b']' => deep -= 1,
                            b' ' | b'(' | b')' | b'"' if deep <= 0 => break,
                            _ => {}
                        }
                        at += 1;
                    }
                    at = at.max(start + 1);
                    let word = String::from_utf8_lossy(&line[start..at]).into_owned();
                    open.last_mut().expect("one is always open").push(if word.eq_ignore_ascii_case("NIL") { Value::Nil } else { Value::Atom(word) });
                }
            }
        }
        while open.len() > 1 {
            let done = open.pop().unwrap_or_default();
            open.last_mut().expect("more than one").push(Value::List(done));
        }
        Ok(open.pop().unwrap_or_default())
    }
}

/// The name of a folder as a person reads it. IMAP writes other letters than the plain ones between `&` and `-`.
pub fn plain(name: &str) -> String {
    let (mut out, mut rest) = (String::new(), name);
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let Some((code, end)) = after.split_once('-') else {
            out.push('&');
            out.push_str(after);
            return out;
        };
        if code.is_empty() {
            out.push('&');
        } else {
            let bytes = crate::mime::unpack(code.replace(',', "/").as_bytes(), "base64");
            let letters: Vec<u16> = bytes.chunks_exact(2).map(|two| u16::from_be_bytes([two[0], two[1]])).collect();
            out.push_str(&String::from_utf16_lossy(&letters));
        }
        rest = end;
    }
    out + rest
}

/// The same the other way round.
pub fn coded(name: &str) -> String {
    let (mut out, mut strange) = (String::new(), vec![]);
    let flush = |out: &mut String, strange: &mut Vec<u16>| {
        if !strange.is_empty() {
            let bytes: Vec<u8> = strange.iter().flat_map(|letter| letter.to_be_bytes()).collect();
            out.push_str(&format!("&{}-", pack(&bytes).trim_end_matches('=').replace('/', ",")));
            strange.clear();
        }
    };
    for letter in name.chars() {
        if (' '..='~').contains(&letter) {
            flush(&mut out, &mut strange);
            out.push(letter);
            if letter == '&' {
                out.push('-');
            }
        } else {
            strange.extend(letter.encode_utf16(&mut [0; 2]).iter());
        }
    }
    flush(&mut out, &mut strange);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_folders() {
        for (name, code) in [("Terkirim", "Terkirim"), ("R&D", "R&-D"), ("Entwürfe", "Entw&APw-rfe"), ("台北/日本語", "&U,BTFw-/&ZeVnLIqe-")] {
            assert_eq!((coded(name), plain(code)), (code.to_string(), name.to_string()));
        }
        assert_eq!(plain("a&b"), "a&b");
        assert_eq!(numbers([1, 2, 3, 7, 9, 10]), "1:3,7,9:10");
        assert_eq!(runs("1:3,7,10:9"), [(1, 3), (7, 7), (9, 10)]);
    }
}
