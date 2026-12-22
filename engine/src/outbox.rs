//! Mails on their way out. No mail is ever sent twice.
//!
//! A mail first becomes a draft at Gmail, and then that draft is sent. Gmail uses the draft up when it sends it, so after a lost answer the
//! draft itself tells what happened: when it is still there after a minute, nothing went out and the same draft may be sent again. When it is
//! gone, the sent copy in its conversation is the proof. Without that proof the person is told, and nothing is sent again.
use rusqlite::{OptionalExtension, Result, Transaction, params};
use serde::Deserialize;

use crate::changes;
use crate::message::{Message, encode};
use crate::store::Store;
use crate::sync::{Method, Reply};

/// So long after a lost call, in milliseconds, Gmail may still carry it out.
const LATE: i64 = 60_000;
/// How long to look for the sent copy.
const SEARCH: i64 = 300_000;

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
    Find,
    Send,
    Look,
    Proof,
    Leftovers,
    Remove,
}

#[derive(Debug, PartialEq)]
pub enum Post {
    Sent(i64),
    /// The mail did not go out, or nobody knows. Gmail's words, or empty when there is no answer to be had.
    Stuck(i64, String),
}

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
    /// Puts a mail in the outbox. It leaves at `after`, in milliseconds since 1970. `marker` is its Message-ID without the brackets, and `thread`
    /// is the conversation it answers.
    pub fn post(&mut self, account: u16, raw: &[u8], marker: &str, thread: Option<u64>, after: i64) -> Result<i64> {
        self.step(|step| {
            step.prepare_cached("INSERT INTO outbox (account, after, marker, raw, thread) VALUES (?, ?, ?, ?, ?)")?
                .execute(params![account, after, marker, raw, thread.map_or(String::new(), |thread| format!("{thread:x}"))])?;
            Ok(step.last_insert_rowid())
        })
    }

    /// Takes a mail back that was not sent yet. False when it is too late.
    pub fn take_back(&mut self, id: i64) -> Result<bool> {
        self.step(|step| {
            Ok(step.execute("DELETE FROM outbox WHERE id = ? AND step = 0 AND untidy = 0", [id])? + step.execute("UPDATE outbox SET step = 6 WHERE id = ? AND step = 0 AND untidy = 1", [id])? > 0)
        })
    }
}

/// The next mail that has something to do now.
pub(crate) fn next(step: &Transaction, account: u16, busy: &[i64], now: i64) -> Result<Option<(Out, Ask)>> {
    let mut all = step.prepare_cached("SELECT id, marker, thread, draft, step, at, first, untidy, after FROM outbox WHERE account = ? AND step != 4 ORDER BY id")?;
    let mut rows = all.query([account])?;
    while let Some(row) = rows.next()? {
        let out = Out {
            id: row.get(0)?, marker: row.get(1)?, thread: row.get(2)?, draft: row.get(3)?, step: STEPS[usize::from(row.get::<_, u8>(4)?).min(6)],
            at: row.get(5)?, first: row.get(6)?, untidy: row.get(7)?,
        };
        let rested = |ms: i64| now >= out.at + ms;
        let ask = match out.step {
            Step::New if now >= row.get(8)? => Ask::Make,
            Step::Making if rested(3_000) => Ask::Find,
            Step::Ready => Ask::Send,
            Step::Sending if rested(2_000) => Ask::Look,
            Step::Gone if rested(1_000) => Ask::Proof,
            Step::Tidy if now >= out.first + changes::LATE && rested(1_000) => if out.draft.is_empty() { Ask::Leftovers } else { Ask::Remove },
            _ => continue,
        };
        if !busy.contains(&out.id) {
            return Ok(Some((out, ask)));
        }
    }
    Ok(None)
}

impl Out {
    fn save(&self, step: &Transaction, trouble: &str) -> Result<()> {
        step.prepare_cached("UPDATE outbox SET thread = ?, draft = ?, step = ?, at = ?, first = ?, untidy = ?, trouble = ? WHERE id = ?")?
            .execute(params![self.thread, self.draft, self.step as u8, self.at, self.first, self.untidy, trouble, self.id]).map(|_| ())
    }

    /// Writes down that the call is about to go out, and gives the call.
    pub fn begin(&self, step: &Transaction, ask: &Ask, now: i64) -> Result<(Method, String, Option<String>)> {
        let found = format!("drafts?q=rfc822msgid:{}", self.marker);
        Ok(match ask {
            Ask::Make => {
                Self { step: Step::Making, at: now, first: now, untidy: true, ..self.clone() }.save(step, "")?;
                let raw: Vec<u8> = step.prepare_cached("SELECT raw FROM outbox WHERE id = ?")?.query_row([self.id], |row| row.get(0))?;
                let thread = if self.thread.is_empty() { String::new() } else { format!(r#","threadId":"{}""#, self.thread) };
                (Method::Post, "drafts".into(), Some(format!(r#"{{"message":{{"raw":"{}"{thread}}}}}"#, encode(&raw))))
            }
            Ask::Send => {
                Self { step: Step::Sending, at: now, first: now, ..self.clone() }.save(step, "")?;
                (Method::Post, "drafts/send".into(), Some(format!(r#"{{"id":"{}"}}"#, self.draft)))
            }
            Ask::Find | Ask::Leftovers => (Method::Get, found, None),
            Ask::Look => (Method::Get, format!("drafts/{}?format=minimal", self.draft), None),
            Ask::Proof => (Method::Get, format!("threads/{}?format=minimal", self.thread), None),
            Ask::Remove => (Method::Delete, format!("drafts/{}", self.draft), None),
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
                (self.draft, self.thread) = (draft.id, draft.message.thread_id);
            }
            (Ask::Make, _) if reply.is_lost() => (self.step, self.first, self.untidy) = (Step::Making, now, true),
            (Ask::Send, _) if reply.is_lost() => (self.step, self.first) = (Step::Sending, now),
            (Ask::Send, Reply::Answer(200, _)) => {
                news = Some(Post::Sent(self.id));
                (self.step, self.draft) = (Step::Tidy, String::new());
            }
            (Ask::Send, Reply::Answer(404, _)) => (self.step, self.first) = (Step::Gone, now),
            (Ask::Make | Ask::Send, Reply::Answer(_, body)) => {
                self.step = Step::Stuck;
                trouble = String::from_utf8_lossy(body).into_owned();
                news = Some(Post::Stuck(self.id, trouble.clone()));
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
                // shortcut: a mail that the person sent into the same conversation from another device within these minutes would count as well.
                let sent = |m: &Message| m.label_ids.iter().any(|label| label == "SENT") && m.internal_date.parse().is_ok_and(|at: i64| at >= self.first - SEARCH);
                if thread.messages.iter().any(sent) {
                    news = Some(Post::Sent(self.id));
                    (self.step, self.draft) = (Step::Tidy, String::new());
                } else if now >= self.first + SEARCH {
                    self.step = Step::Stuck;
                    news = Some(Post::Stuck(self.id, String::new()));
                }
            }
            (Ask::Leftovers, Reply::Answer(200, body)) => {
                let found: Drafts = serde_json::from_slice(body).unwrap_or_default();
                match found.drafts.into_iter().next() {
                    Some(draft) => self.draft = draft.id,
                    None => self.untidy = false,
                }
            }
            (Ask::Remove, Reply::Answer(200 | 204 | 404, _)) => self.draft = String::new(),
            _ => {}
        }
        if self.step == Step::Tidy && !self.untidy {
            step.prepare_cached("DELETE FROM outbox WHERE id = ?")?.execute([self.id])?;
        } else {
            self.save(step, &trouble)?;
        }
        Ok(news)
    }
}
