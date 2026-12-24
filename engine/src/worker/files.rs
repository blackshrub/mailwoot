//! Reads the files of the mails on this Mac, so that a search finds a mail by what its files say. One file at a time, after everything that somebody
//! waits for. Only the words stay: the file itself is let go of as soon as it was read.
use std::collections::BTreeMap;

use super::{Event, HOUR, Result, Worker};
use crate::inside::{self, Kind};
use crate::message::{Attached, Message, attached};
use crate::sync::Reply;

/// Not before this time after the start, in milliseconds.
const START: i64 = 60_000;
/// Between two mails, so that a Mac with much to read stays cool.
const PAUSE: i64 = 1_000;
/// How long to wait while something else is going on, and after something went wrong.
const LATER: i64 = 5_000;
const TROUBLE: i64 = 60_000;
/// A mail that could not be read so often is left alone until the next start.
const TRIES: u32 = 3;
/// Of one mail so many files are read. More of them are photos of one evening.
const MOST: usize = 12;
/// Larger files are only read once somebody has opened them.
const LARGE: u32 = 8 << 20;
/// A picture inside of the text is mostly a logo. Only a large one can be a photo of something that has words.
const LOGO: u32 = 96 << 10;

/// What reads a file: its bytes, its kind, and who gets the words.
pub type Reader = fn(Vec<u8>, Kind, Box<dyn FnOnce(Option<String>) + Send>);

/// How far the reading is.
#[derive(Default)]
pub(super) struct Files {
    next: i64,
    now: Option<Reading>,
    /// How often a mail went wrong.
    failed: BTreeMap<u32, u32>,
    /// The way into the net costs money by the byte.
    pub(super) dear: bool,
}

struct Reading {
    mail: u32,
    /// The file that is on its way or being read.
    at: Option<(String, Kind)>,
    left: Vec<Attached>,
    words: Vec<(String, String)>,
    began: i64,
}

impl Worker {
    /// Begins with the files of another mail when nothing else is going on. Says when to come back.
    pub(super) fn read_files(&mut self, now: i64) -> Result<i64> {
        if self.around.read.is_none() || self.files.dear || self.files.now.is_some() {
            return Ok(now + HOUR);
        }
        if self.files.next == 0 {
            self.files.next = now + START;
        }
        if now < self.files.next {
            return Ok(self.files.next);
        }
        let Some((mail, names)) = self.store.unopened(|mail| self.files.failed.get(&mail).is_none_or(|tries| *tries < TRIES))? else { return Ok(now + HOUR) };
        if self.doing.left > 0 || self.looking > 0 {
            self.files.next = now + LATER;
            return Ok(self.files.next);
        }
        self.files.now = Some(Reading { mail, at: None, left: vec![], words: vec![], began: now });
        if names.lines().any(|name| inside::kind(name, "").is_some()) {
            let (account, gmail) = self.store.gmail(mail)?;
            self.pay(account, 60.0, now);
            let back = self.back.clone();
            self.get_later(account, &format!("messages/{gmail:x}?format=full"), Box::new(move |reply| drop(back.send(Event::Listed(mail, reply)))));
        } else {
            self.next_file(now)?;
        }
        Ok(now + HOUR)
    }

    /// The mail with the names of its files is here.
    pub(super) fn listed(&mut self, mail: u32, reply: &Reply, now: i64) -> Result<()> {
        let Some(reading) = self.files.now.as_mut().filter(|reading| reading.mail == mail) else { return Ok(()) };
        match reply {
            Reply::Answer(200, body) => {
                let wanted = |file: &Attached| match inside::kind(&file.name, &file.kind) {
                    Some(Kind::Photo) if !file.id.is_empty() => (LOGO..=LARGE).contains(&file.size),
                    Some(_) => file.size <= LARGE,
                    None => false,
                };
                reading.left = serde_json::from_slice::<Message>(body).map(|whole| whole.files().into_iter().filter(wanted).take(MOST).collect()).unwrap_or_default();
                // The last one is taken first.
                reading.left.reverse();
                self.next_file(now)
            }
            // It is gone there, and will be gone here soon.
            Reply::Answer(404 | 410, _) => self.next_file(now),
            _ => self.leave_file(reply, now),
        }
    }

    /// The bytes of the file are here.
    pub(super) fn brought_file(&mut self, mail: u32, reply: &Reply, now: i64) -> Result<()> {
        if self.files.now.as_ref().is_none_or(|reading| reading.mail != mail) {
            return Ok(());
        }
        match reply {
            Reply::Answer(200, body) => self.read_file(mail, attached(body).unwrap_or_default(), now),
            Reply::Answer(400 | 404 | 410, _) => self.next_file(now),
            _ => self.leave_file(reply, now),
        }
    }

    fn read_file(&mut self, mail: u32, bytes: Vec<u8>, now: i64) -> Result<()> {
        let kind = self.files.now.as_ref().and_then(|reading| reading.at.as_ref()).map(|at| at.1);
        let (Some(read), Some(kind)) = (self.around.read, kind) else { return self.next_file(now) };
        let back = self.back.clone();
        read(bytes, kind, Box::new(move |words| drop(back.send(Event::Read(mail, words)))));
        Ok(())
    }

    /// Somebody has read the file and says what is in it.
    pub(super) fn file_says(&mut self, mail: u32, words: Option<String>, now: i64) -> Result<()> {
        let Some(reading) = self.files.now.as_mut().filter(|reading| reading.mail == mail) else { return Ok(()) };
        if let Some(((name, _), words)) = reading.at.take().zip(words) {
            reading.words.push((name, words));
        }
        self.next_file(now)
    }

    fn next_file(&mut self, now: i64) -> Result<()> {
        let Some(reading) = &mut self.files.now else { return Ok(()) };
        let mail = reading.mail;
        while let Some(file) = reading.left.pop() {
            let Some(kind) = inside::kind(&file.name, &file.kind) else { continue };
            reading.at = Some((file.name, kind));
            if file.at.is_empty() {
                return self.read_file(mail, file.here, now);
            }
            let (account, gmail) = self.store.gmail(mail)?;
            self.pay(account, 20.0, now);
            let back = self.back.clone();
            self.get_later(account, &format!("messages/{gmail:x}/attachments/{}", file.at), Box::new(move |reply| drop(back.send(Event::Brought(mail, reply)))));
            return Ok(());
        }
        let Some(reading) = self.files.now.take() else { return Ok(()) };
        self.files.failed.remove(&mail);
        // It rests twice as long as it worked.
        self.files.next = now + PAUSE.max(2 * (now - reading.began));
        if self.store.keep_words(mail, &reading.words)? {
            self.late.push(mail);
            self.feed()?;
            self.show_again(mail)?;
        }
        Ok(())
    }

    /// Not now. It is tried again later.
    fn leave_file(&mut self, reply: &Reply, now: i64) -> Result<()> {
        // Without a network it is not the fault of the mail.
        if let Some(reading) = self.files.now.take() && !matches!(reply, Reply::Unsent) {
            *self.files.failed.entry(reading.mail).or_default() += 1;
        }
        self.files.next = now + TROUBLE;
        Ok(())
    }

    fn pay(&mut self, account: u16, units: f64, now: i64) {
        self.each.iter_mut().filter(|own| own.account.id == account).for_each(|own| own.sync.spend(units, now));
    }
}
