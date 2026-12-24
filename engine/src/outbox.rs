//! Mails on their way out. No mail is ever sent twice.
//!
//! A mail first becomes a draft at Gmail, and then that draft is sent. Gmail uses the draft up when it sends it, so after a lost answer the
//! draft itself tells what happened: when it is still there after a minute, nothing went out and the same draft may be sent again. When it is
//! gone, the sent copy in its conversation is the proof. Without that proof the person is told, and nothing is sent again.
//!
//! A mail that is still being written goes the same way as far as its draft, which is then replaced each time the person has changed it. All
//! of this hangs on the Message-ID: it stays the same from the first word until the mail is sent or thrown away.
use rusqlite::{OptionalExtension, Result, Transaction, params};
use serde::Deserialize;

use crate::changes;
use crate::message::Message;
use crate::store::Store;
use crate::sync::{Method, Reply};

/// So long after a lost call, in milliseconds, Gmail may still carry it out.
const LATE: i64 = 60_000;
/// How long to look for the sent copy.
const SEARCH: i64 = 300_000;
/// So long the draft of a mail is remembered. After that it is looked for again, which takes one more call.
const REMEMBERED: i64 = 86_400_000;

/// A mail that leaves later than this is a draft at Gmail until then, so the person sees it everywhere and it survives this Mac.
const SOON: i64 = 60_000;

/// What the person wants with a mail.
const SEND: u8 = 0;
const KEEP: u8 = 1;
const AWAY: u8 = 2;

/// The mails that have something to do before the time in the first parameter.
pub(crate) const WAITING: &str = "(step != 4 OR wish = 2) AND NOT (step = 2 AND wish = 1 AND known = version AND untidy = 0) AND NOT (step IN (0, 2) AND wish = 0 AND after > ?1 AND (after <= ?1 + 60000 OR step = 2 AND known = version))";

/// A mail as the person has written it so far.
pub struct Written<'a> {
    pub account: u16,
    pub raw: &'a [u8],
    /// Its Message-ID without the brackets.
    pub marker: &'a str,
    /// The conversation it answers.
    pub thread: Option<u64>,
    /// Gmail may have a draft of it already.
    pub old: bool,
    /// The person wants to be told at this second since 1970 if nobody has answered. 0 for not.
    pub remind: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    New = 0,
    /// The draft was asked for, and the answer is not known.
    Making = 1,
    Ready = 2,
    /// It was to be sent, and the answer is not known.
    Sending = 3,
    /// The person has to decide. `trouble` says why.
    Stuck = 4,
    /// The draft is gone. Is there a sent copy?
    Gone = 5,
    /// It is sent, but a second draft may be left over from a lost answer.
    Tidy = 6,
}

const STEPS: [Step; 7] = [Step::New, Step::Making, Step::Ready, Step::Sending, Step::Stuck, Step::Gone, Step::Tidy];

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ask {
    Make,
    Change,
    Find,
    Send,
    Look,
    Proof,
    Leftovers,
    Remove,
}

/// What became of a mail, by its marker.
#[derive(Debug, PartialEq)]
pub enum Post {
    Sent(String),
    /// The mail did not go out, or nobody knows. Gmail's answer, or empty when there is none to be had.
    Stuck(String, String),
}

/// A call: how, where to, its JSON, and the mail that goes with it.
pub(crate) type Going = (Method, String, Option<String>, Option<Vec<u8>>);

#[derive(Clone, Debug)]
pub(crate) struct Out {
    pub id: i64,
    marker: String,
    thread: String,
    draft: String,
    step: Step,
    at: i64,
    first: i64,
    untidy: bool,
    /// Goes up with every change by the person. `known` is the one that Gmail's draft has.
    version: i64,
    known: i64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Draft<'a> {
    id: String,
    #[serde(borrow)]
    message: Message<'a>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Drafts<'a> {
    #[serde(borrow)]
    drafts: Vec<Draft<'a>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Thread<'a> {
    #[serde(borrow)]
    messages: Vec<Message<'a>>,
}

impl Store {
    /// Puts a mail in the outbox. It leaves at `after`, in milliseconds since 1970, or stays a draft without that. Gives its number, or nothing
    /// when a mail with this marker is already on its way or thrown away: then it needs another marker.
    pub fn write(&mut self, mail: &Written, after: Option<i64>) -> Result<Option<i64>> {
        // An empty marker would find any draft.
        if mail.marker.is_empty() || mail.marker.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return Ok(None);
        }
        let (wish, after) = (if after.is_some() { SEND } else { KEEP }, after.unwrap_or_default());
        self.step(|step| {
            let known: Option<(i64, u8, u8)> = step.prepare_cached("SELECT id, step, wish FROM outbox WHERE account = ? AND marker = ?")?
                .query_row(params![mail.account, mail.marker], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).optional()?;
            match known {
                Some((id, 0 | 1 | 2 | 4, SEND | KEEP)) => {
                    // Nothing is under way for one that was stuck, so it may begin again.
                    step.prepare_cached("UPDATE outbox SET raw = ?, after = ?, wish = ?, remind = ?, version = version + 1, trouble = '',
                        step = CASE WHEN step != 4 THEN step WHEN draft = '' THEN 0 ELSE 2 END WHERE id = ?")?.execute(params![mail.raw, after, wish, mail.remind, id])?;
                    Ok(Some(id))
                }
                Some(_) => Ok(None),
                None => {
                    let thread = mail.thread.map_or(String::new(), |thread| format!("{thread:x}"));
                    step.prepare_cached("INSERT INTO outbox (account, after, marker, raw, thread, wish, step, remind) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")?
                        .execute(params![mail.account, after, mail.marker, mail.raw, thread, wish, if mail.old { Step::Making } else { Step::New } as u8, mail.remind])?;
                    Ok(Some(step.last_insert_rowid()))
                }
            }
        })
    }

    /// The number of a mail in the outbox.
    pub fn outgoing(&self, account: u16, marker: &str) -> Result<Option<i64>> {
        self.0.prepare_cached("SELECT id FROM outbox WHERE account = ? AND marker = ?")?.query_row(params![account, marker], |row| row.get(0)).optional()
    }

    /// The mails that leave later: account, marker and when, in milliseconds.
    pub fn scheduled(&self, now: i64) -> Result<Vec<(u16, String, i64)>> {
        self.0.prepare_cached("SELECT account, marker, after FROM outbox WHERE wish = 0 AND step IN (0, 1, 2) AND after > ? ORDER BY after")?
            .query_map([now], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?.collect()
    }

    /// When the next mail of this conversation leaves that the person scheduled, in seconds since 1970.
    pub fn leaves(&self, account: u16, thread: u64, now: i64) -> Result<Option<u32>> {
        self.0.prepare_cached("SELECT min(after) / 1000 FROM outbox WHERE account = ? AND thread = ? AND wish = 0 AND step IN (0, 1, 2) AND after > ?")?
            .query_row(params![account, format!("{thread:x}"), now + SOON], |row| row.get(0))
    }

    /// When the person wants to be told about a mail that nobody answered, by its marker. 0 for not.
    pub fn reminds(&self, marker: &str) -> u32 {
        self.0.prepare_cached("SELECT remind FROM outbox WHERE marker = ?").and_then(|mut one| one.query_row([marker], |row| row.get(0))).unwrap_or(0)
    }

    /// Stops a mail that was not sent yet, and keeps it as a draft. False when it is too late.
    pub fn take_back(&mut self, id: i64) -> Result<bool> {
        self.step(|step| Ok(step.execute("UPDATE outbox SET wish = 1 WHERE id = ? AND step IN (0, 1, 2) AND wish = 0", [id])? > 0))
    }

    /// Throws a mail away that was not sent, and its draft at Gmail with it.
    pub fn throw_away(&mut self, id: i64) -> Result<()> {
        self.step(|step| step.execute("UPDATE outbox SET wish = 2 WHERE id = ? AND step IN (0, 1, 2, 4)", [id]).map(|_| ()))
    }
}

/// The next mail that has something to do now.
pub(crate) fn next(step: &Transaction, account: u16, busy: &[i64], now: i64) -> Result<Option<(Out, Ask)>> {
    let mut all = step.prepare_cached("SELECT id, marker, thread, draft, step, at, first, untidy, version, known, after, wish FROM outbox WHERE account = ? AND (step != 4 OR wish = 2) ORDER BY id")?;
    let all = all.query_map([account], |row| {
        let out = Out {
            id: row.get(0)?, marker: row.get(1)?, thread: row.get(2)?, draft: row.get(3)?, step: STEPS[usize::from(row.get::<_, u8>(4)?).min(6)],
            at: row.get(5)?, first: row.get(6)?, untidy: row.get(7)?, version: row.get(8)?, known: row.get(9)?,
        };
        Ok((out, row.get::<_, i64>(10)?, row.get::<_, u8>(11)?))
    })?.collect::<Result<Vec<_>>>()?;
    for (mut out, after, wish) in all {
        if busy.contains(&out.id) {
            continue;
        }
        if wish == AWAY && matches!(out.step, Step::New | Step::Making | Step::Ready | Step::Stuck) {
            // Nobody has looked yet whether Gmail has a draft of it.
            out.untidy |= out.step == Step::Making;
            out.step = Step::Tidy;
            out.leave(step, "")?;
        }
        let rested = |ms: i64| now >= out.at + ms;
        let ask = match out.step {
            Step::New if wish == KEEP || now >= after || after > now + SOON => Ask::Make,
            Step::Making if rested(3_000) => Ask::Find,
            Step::Ready if wish == SEND && now >= after => Ask::Send,
            Step::Ready if (wish == KEEP || after > now + SOON) && out.known != out.version && rested(3_000) => Ask::Change,
            // A lost answer may have left a second draft of it, or an older text in this one.
            Step::Ready if wish == KEEP && out.untidy && now >= out.first + changes::LATE && rested(1_000) => Ask::Leftovers,
            Step::Ready if wish == KEEP && !out.untidy && out.known == out.version && rested(REMEMBERED) => {
                step.prepare_cached("DELETE FROM outbox WHERE id = ?")?.execute([out.id])?;
                continue;
            }
            Step::Sending if rested(2_000) => Ask::Look,
            Step::Gone if rested(1_000) => Ask::Proof,
            Step::Tidy if !out.draft.is_empty() && rested(1_000) => Ask::Remove,
            Step::Tidy if out.untidy && now >= out.first + changes::LATE && rested(1_000) => Ask::Leftovers,
            _ => continue,
        };
        return Ok(Some((out, ask)));
    }
    Ok(None)
}

impl Out {
    fn save(&self, step: &Transaction, trouble: &str) -> Result<()> {
        step.prepare_cached("UPDATE outbox SET thread = ?, draft = ?, step = ?, at = ?, first = ?, untidy = ?, known = ?, trouble = ? WHERE id = ?")?
            .execute(params![self.thread, self.draft, self.step as u8, self.at, self.first, self.untidy, self.known, trouble, self.id]).map(|_| ())
    }

    /// Writes it down, or forgets it when nothing is left to do.
    fn leave(&self, step: &Transaction, trouble: &str) -> Result<()> {
        if self.step == Step::Tidy && !self.untidy && self.draft.is_empty() {
            return step.prepare_cached("DELETE FROM outbox WHERE id = ?")?.execute([self.id]).map(|_| ());
        }
        self.save(step, trouble)
    }

    /// Gmail has sent it and knows it by this number, so the wait for an answer begins if the person asked for that.
    fn wait(&self, step: &Transaction, id: &str) -> Result<()> {
        let Some(gmail) = crate::message::number(id) else { return Ok(()) };
        step.prepare_cached("INSERT OR REPLACE INTO wait SELECT account, ?, remind FROM outbox WHERE id = ? AND remind > 0")?.execute(params![gmail.cast_signed(), self.id]).map(|_| ())
    }

    /// Writes down that the call is about to go out, and gives the call.
    pub fn begin(&self, step: &Transaction, ask: &Ask, now: i64) -> Result<Going> {
        let found = format!("drafts?q=rfc822msgid:{}", in_address(&self.marker));
        let raw = || step.prepare_cached("SELECT raw FROM outbox WHERE id = ?")?.query_row([self.id], |row| row.get::<_, Vec<u8>>(0)).map(Some);
        let thread = if self.thread.is_empty() { String::new() } else { format!(r#""threadId":"{}""#, self.thread) };
        Ok(match ask {
            Ask::Make => {
                Self { step: Step::Making, at: now, first: now, untidy: true, ..self.clone() }.save(step, "")?;
                (Method::Post, "drafts".into(), Some(format!(r#"{{"message":{{{thread}}}}}"#)), raw()?)
            }
            Ask::Change => {
                Self { at: now, first: now, untidy: true, ..self.clone() }.save(step, "")?;
                (Method::Put, format!("drafts/{}", self.draft), Some(format!(r#"{{"message":{{{thread}}}}}"#)), raw()?)
            }
            Ask::Send => {
                Self { step: Step::Sending, at: now, first: now, ..self.clone() }.save(step, "")?;
                // A changed mail goes along once more: a change whose answer was lost may still reach the draft, and bring an older text back.
                let raw = if self.version > 1 || self.known != self.version { raw()? } else { None };
                (Method::Post, "drafts/send".into(), Some(format!(r#"{{"id":"{}","message":{{{thread}}}}}"#, self.draft)), raw)
            }
            Ask::Find | Ask::Leftovers => (Method::Get, found, None, None),
            Ask::Look => (Method::Get, format!("drafts/{}?format=minimal", self.draft), None, None),
            // Our own office knows which mail is meant. Gmail tells only what else is in the conversation.
            Ask::Proof if changes::has_folders(step, step.query_row("SELECT account FROM outbox WHERE id = ?", [self.id], |row| row.get(0))?)? => (Method::Get, format!("threads/{}?format=minimal&of={}", self.thread, in_address(&self.marker)), None, None),
            Ask::Proof => (Method::Get, format!("threads/{}?format=minimal", self.thread), None, None),
            Ask::Remove => (Method::Delete, format!("drafts/{}", self.draft), None, None),
        })
    }

    pub fn answer(mut self, step: &Transaction, ask: &Ask, reply: &Reply, now: i64) -> Result<Option<Post>> {
        let still: Option<i64> = step.prepare_cached("SELECT id FROM outbox WHERE id = ?")?.query_row([self.id], |row| row.get(0)).optional()?;
        if still.is_none() {
            return Ok(None);
        }
        let mut news = None;
        let mut trouble = String::new();
        let (before, at_before) = (self.step, self.at);
        self.at = now;
        match (ask, reply) {
            // Gmail never saw it, so everything is as before the call.
            (_, reply) if reply.is_refused_for_now() => (self.step, self.at) = (before, if *ask == Ask::Make || *ask == Ask::Send { at_before } else { now }),
            (Ask::Make, Reply::Answer(200, body)) => {
                let draft: Draft = serde_json::from_slice(body).unwrap_or_default();
                // Without a readable number the draft is looked for, as after a lost answer.
                (self.step, self.untidy) = if draft.id.is_empty() { (Step::Making, true) } else { (Step::Ready, self.untidy) };
                (self.draft, self.thread, self.known) = (draft.id, draft.message.thread_id, self.version);
            }
            (Ask::Change, Reply::Answer(200, _)) => self.known = self.version,
            (Ask::Change, _) if reply.is_lost() => (self.first, self.untidy) = (now, true),
            // Somebody threw the draft away elsewhere, but the person here goes on writing.
            (Ask::Change, Reply::Answer(404, _)) => (self.step, self.draft) = (Step::New, String::new()),
            (Ask::Make, _) if reply.is_lost() => (self.step, self.first, self.untidy) = (Step::Making, now, true),
            (Ask::Send, _) if reply.is_lost() => (self.step, self.first) = (Step::Sending, now),
            (Ask::Send, Reply::Answer(200, body)) => {
                let mail: Message = serde_json::from_slice(body).unwrap_or_default();
                self.wait(step, &mail.id)?;
                news = Some(Post::Sent(self.marker.clone()));
                (self.step, self.draft) = (Step::Tidy, String::new());
            }
            (Ask::Send, Reply::Answer(404, _)) => (self.step, self.first) = (Step::Gone, now),
            (Ask::Make | Ask::Change | Ask::Send, Reply::Answer(..500, body)) => {
                self.step = Step::Stuck;
                trouble = String::from_utf8_lossy(body).into_owned();
                news = Some(Post::Stuck(self.marker.clone(), trouble.clone()));
            }
            (Ask::Find, Reply::Answer(200, body)) => {
                let found: Drafts = serde_json::from_slice(body).unwrap_or_default();
                self.step = Step::New;
                if let Some(draft) = found.drafts.into_iter().next() {
                    (self.step, self.draft, self.thread) = (Step::Ready, draft.id, draft.message.thread_id);
                }
            }
            (Ask::Look, Reply::Answer(200, _)) if now >= self.first + LATE => self.step = Step::Ready,
            (Ask::Look, Reply::Answer(404, _)) => self.step = Step::Gone,
            (Ask::Proof, Reply::Answer(200 | 404, body)) => {
                let thread: Thread = serde_json::from_slice(body).unwrap_or_default();
                // shortcut: at Gmail a mail that the person sent into the same conversation from another device within these minutes would count as well.
                let sent = |m: &Message| m.label_ids.iter().any(|label| label == "SENT") && m.internal_date.parse().is_ok_and(|at: i64| at >= self.first - SEARCH);
                if let Some(mail) = thread.messages.iter().find(|m| sent(m)) {
                    self.wait(step, &mail.id)?;
                    news = Some(Post::Sent(self.marker.clone()));
                    (self.step, self.draft) = (Step::Tidy, String::new());
                } else if now >= self.first + SEARCH {
                    (self.step, self.draft) = (Step::Stuck, String::new());
                    news = Some(Post::Stuck(self.marker.clone(), String::new()));
                }
            }
            (Ask::Leftovers, Reply::Answer(200, body)) => {
                let found: Drafts = serde_json::from_slice(body).unwrap_or_default();
                match found.drafts.into_iter().find(|draft| draft.id != self.draft) {
                    // The mail is still being written, so the other draft goes a way of its own.
                    Some(draft) if self.step == Step::Ready => {
                        step.prepare_cached("INSERT INTO outbox (account, after, marker, raw, thread, draft, step, wish) SELECT account, 0, '', x'', '', ?, 6, 2 FROM outbox WHERE id = ?")?
                            .execute(params![draft.id, self.id])?;
                    }
                    Some(draft) => self.draft = draft.id,
                    // Changes whose answers were lost have come by now, maybe with an older text and after newer ones. So the last one goes once more.
                    None => (self.untidy, self.known) = (false, 0),
                }
            }
            (Ask::Remove, Reply::Answer(200 | 204 | 404, _)) => self.draft = String::new(),
            _ => {}
        }
        self.leave(step, &trouble)?;
        Ok(news)
    }
}

/// Text as a part of an address.
pub(crate) fn in_address(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~@".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scheduled_mail_says_when_it_leaves() {
        let path = std::env::temp_dir().join(format!("email-leaves-{}.db", std::process::id()));
        let mut store = Store::open(&path).unwrap();
        store.0.execute_batch("INSERT INTO accounts (id, name, address, color) VALUES (1, 'a', 'a@mail.example', 0)").unwrap();
        let written = |marker, thread| Written { account: 1, raw: b"B", marker, thread: Some(thread), old: false, remind: 0 };
        store.write(&written("a@mail.example", 0xab), Some(9_000_000)).unwrap();
        store.write(&written("b@mail.example", 0xab), Some(5_000_000)).unwrap();
        store.write(&written("c@mail.example", 0xcd), None).unwrap();
        let leaves = |thread, now| store.leaves(1, thread, now).unwrap();
        assert_eq!((leaves(0xab, 0), leaves(0xab, 6_000_000), leaves(0xab, 9_000_000)), (Some(5000), Some(9000), None));
        // A draft, and another conversation.
        assert_eq!((leaves(0xcd, 0), leaves(0xef, 0)), (None, None));
        drop(store);
        let _ = std::fs::remove_file(path);
    }
}
