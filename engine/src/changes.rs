//! What the person did to their mails, until Gmail has it too.
//!
//! A click shows at once and is written to `mails` and `changes` in one step. A change is a wanted state, such as "not in the Inbox", never a
//! command to repeat blindly, so sending it twice does no harm. It is done only when Gmail's own record of changes, or a look at the mail,
//! shows the wanted state. An OK alone does not count, and a lost answer means that the call may still be carried out for a while.
use std::collections::HashSet;

use rusqlite::{OptionalExtension, Result, Row, Transaction, params};

use crate::index::{BACK, DRAFT, FLAGGED, GONE, INBOX, Mail, PINNED, SENT, SNOOZED, SPAM, TRASH, UNREAD, WAITS};
use crate::outbox::{self, Thrown};
use crate::store::{Store, bytes, numbers};

/// So long after a lost call, in milliseconds, its effect may still show up.
pub(crate) const LATE: i64 = 90_000;
/// Gmail may take so long to show a change that it said yes to.
pub(crate) const SLOW: i64 = 30_000;
/// Gmail said yes so many times without doing it.
const TRIES: u32 = 4;

/// Labels of Gmail that have a bit of their own.
pub(crate) const FLAGS: [(&str, u16); 7] =
    [("INBOX", INBOX), ("UNREAD", UNREAD), ("STARRED", FLAGGED), ("SENT", SENT), ("DRAFT", DRAFT), ("TRASH", TRASH), ("SPAM", SPAM)];

/// What Gmail does not know. It is kept only here, so nothing is sent about it.
const OWN: [(&str, u16); 4] = [("PINNED", PINNED), ("SNOOZED", SNOOZED), ("BACK", BACK), ("WAITS", WAITS)];

fn bit(label: &str) -> Option<u16> {
    FLAGS.iter().chain(&OWN).find(|(name, _)| *name == label).map(|(_, bit)| *bit)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Archive,
    Inbox,
    Trash,
    Spam,
    Read,
    Unread,
    Flag,
    Unflag,
    Label(u32),
    Unlabel(u32),
    /// Into the place with this label, and out of the one with the other.
    Move(u32, Option<u32>),
    Pin,
    Unpin,
    /// Out of the Inbox until this second.
    Snooze(u32),
    /// Comes back at this second if nobody has answered until then. It stays where it is.
    Remind(u32),
    /// Waits for no answer any more.
    Unremind,
}

/// What takes the last action back.
#[derive(Debug, Default)]
pub struct Undo(Vec<(u32, Vec<(String, bool)>)>, Vec<(u32, Thrown)>);

/// A change that Gmail did not make. The list shows the state at Gmail again.
#[derive(Debug, PartialEq)]
pub struct Told {
    pub mail: u32,
    pub label: String,
    pub want: bool,
}

/// How a call about changes ended.
#[derive(Clone, Copy, PartialEq)]
pub enum End {
    Answered,
    /// No answer. It may have been carried out, or still be on its way.
    Lost,
    /// Certainly not carried out.
    Refused,
}

/// A mail as the lists show it, with what is needed to talk about it with Gmail.
#[derive(Clone, Debug)]
pub(crate) struct Shown {
    pub mail: Mail,
    pub gmail: u64,
    pub history: u64,
}

const SHOWN: &str = "SELECT id, account, thread, date, flags, labels, gmail, history FROM mails WHERE";

fn shown(row: &Row) -> Result<Shown> {
    let mail = Mail {
        id: row.get(0)?, account: row.get(1)?, thread: row.get::<_, i64>(2)?.cast_unsigned(), date: row.get(3)?, flags: row.get(4)?,
        labels: numbers(row.get_ref(5)?.as_blob()?),
    };
    Ok(Shown { mail, gmail: row.get::<_, i64>(6)?.cast_unsigned(), history: row.get::<_, i64>(7)?.cast_unsigned() })
}

pub(crate) fn by_id(step: &Transaction, mail: u32) -> Result<Option<Shown>> {
    step.prepare_cached(&format!("{SHOWN} id = ?"))?.query_row([mail], shown).optional()
}

pub(crate) fn by_gmail(step: &Transaction, account: u16, gmail: u64) -> Result<Option<Shown>> {
    step.prepare_cached(&format!("{SHOWN} account = ? AND gmail = ?"))?.query_row(params![account, gmail.cast_signed()], shown).optional()
}

/// The number of a label of the account. One that is not known yet gets a number, and its name when the labels are read.
pub(crate) fn label_number(step: &Transaction, account: u16, gmail: &str) -> Result<u32> {
    let known = step.prepare_cached("SELECT id FROM labels WHERE account = ? AND gmail = ?")?.query_row(params![account, gmail], |row| row.get(0)).optional()?;
    if let Some(number) = known {
        return Ok(number);
    }
    step.prepare_cached("INSERT INTO labels (account, gmail, name) VALUES (?, ?, '')")?.execute(params![account, gmail])?;
    Ok(step.last_insert_rowid() as u32)
}

/// Labels of Gmail as flags and as numbers.
pub(crate) fn split(step: &Transaction, account: u16, labels: &[String]) -> Result<(u16, Vec<u32>)> {
    let (mut flags, mut own) = (0, vec![]);
    for label in labels {
        match bit(label) {
            Some(bit) => flags |= bit,
            None => own.push(label_number(step, account, label)?),
        }
    }
    own.sort_unstable();
    own.dedup();
    Ok((flags, own))
}

/// A label is gone at Gmail, so no mail has it any more. Gives the mails that had it.
pub(crate) fn forget(step: &Transaction, account: u16, number: u32, label: &str) -> Result<Vec<Mail>> {
    // The blob holds the numbers one after the other, so some of these only look as if they had it.
    let mut had = step.prepare_cached(&format!("{SHOWN} account = ? AND instr(labels, ?)"))?;
    let had = had.query_map(params![account, number.to_le_bytes()], shown)?.collect::<Result<Vec<_>>>()?;
    let mut changed = vec![];
    for mut mail in had.into_iter().filter(|mail| mail.mail.labels.contains(&number)) {
        mail.mail.labels.retain(|own| *own != number);
        mail.save(step)?;
        changed.push(mail.mail);
    }
    step.execute("DELETE FROM changes WHERE label = ? AND mail IN (SELECT id FROM mails WHERE account = ?)", params![label, account])?;
    step.execute("DELETE FROM labels WHERE id = ?", [number])?;
    Ok(changed)
}

impl Shown {
    /// Its labels in Gmail's names, as the list shows them.
    pub fn names(&self, step: &Transaction) -> Result<Vec<String>> {
        let mut names: Vec<String> = FLAGS.iter().filter(|(_, bit)| self.mail.flags & bit != 0).map(|(name, _)| (*name).into()).collect();
        for label in &self.mail.labels {
            names.push(step.prepare_cached("SELECT gmail FROM labels WHERE id = ?")?.query_row([label], |row| row.get(0))?);
        }
        Ok(names)
    }

    fn has(&self, step: &Transaction, label: &str) -> Result<bool> {
        Ok(match bit(label) {
            Some(bit) => self.mail.flags & bit != 0,
            None => self.mail.labels.contains(&label_number(step, self.mail.account, label)?),
        })
    }

    fn show(&mut self, step: &Transaction, label: &str, on: bool) -> Result<()> {
        match bit(label) {
            Some(bit) if on => self.mail.flags |= bit,
            Some(bit) => self.mail.flags &= !bit,
            None => {
                let number = label_number(step, self.mail.account, label)?;
                match (self.mail.labels.binary_search(&number), on) {
                    (Err(at), true) => self.mail.labels.insert(at, number),
                    (Ok(at), false) => _ = self.mail.labels.remove(at),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    pub fn save(&self, step: &Transaction) -> Result<()> {
        let mut save = step.prepare_cached("UPDATE mails SET flags = ?, labels = ?, history = ? WHERE id = ?")?;
        save.execute(params![self.mail.flags, bytes(&self.mail.labels), self.history.cast_signed(), self.mail.id]).map(|_| ())
    }

    /// Takes the mail out of every list, or puts it back. Gmail hears nothing of that.
    pub fn hide(&mut self, step: &Transaction, away: bool) -> Result<()> {
        self.mail.flags = if away { self.mail.flags | GONE } else { self.mail.flags & !GONE };
        self.save(step)
    }

    /// The person wants the label on or off. `unsure` when Gmail may have changed it by itself, as it does for mail in Trash.
    fn click(&mut self, step: &Transaction, label: &str, on: bool, unsure: bool) -> Result<()> {
        let is_on = self.has(step, label)?;
        if OWN.iter().any(|(name, _)| *name == label) {
            return self.show(step, label, on);
        }
        let row = change(step, self.mail.id, label)?;
        // What Gmail shows next can be the trace of an earlier call, so it proves nothing about this click yet.
        let again = unsure || row.as_ref().is_some_and(|row| row.at > 0 || row.loose);
        match row {
            None if is_on == on && !unsure => return Ok(()),
            Some(row) if row.want == on && !row.done && !unsure => return Ok(()),
            // Nothing was sent, and Gmail has it like this already.
            Some(row) if row.at == 0 && !row.done && row.server == Some(on) && !again => {
                step.prepare_cached("DELETE FROM changes WHERE mail = ? AND label = ?")?.execute(params![self.mail.id, label])?;
            }
            _ => {
                let server = match row {
                    _ if again => None,
                    None => Some(is_on),
                    Some(row) => row.server,
                };
                step.prepare_cached(
                    "INSERT INTO changes (mail, label, want, server, again, number) VALUES (?1, ?2, ?3, ?4, ?5, (SELECT ifnull(max(number), 0) + 1 FROM changes))
                     ON CONFLICT DO UPDATE SET want = ?3, server = ?4, again = ?5, done = 0, at = 0, lost = 0, tries = 0, number = excluded.number",
                )?.execute(params![self.mail.id, label, on, server, again])?;
            }
        }
        self.show(step, label, on)
    }

    /// Gmail has the label on or off, in the order in which it happened there. While a change of ours is open this is only noted: it can be the
    /// trace of an earlier click. `settle` judges when everything has been read.
    pub fn server(&mut self, step: &Transaction, label: &str, on: bool) -> Result<()> {
        let Some(row) = change(step, self.mail.id, label)? else { return self.show(step, label, on) };
        // One that is done is only kept because a lost call may still undo it, and then it is sent again.
        let what = if row.done && on != row.want { "done = 0, at = 0" } else { "at = at" };
        step.prepare_cached(&format!("UPDATE changes SET server = ?3, {what} WHERE mail = ?1 AND label = ?2"))?.execute(params![self.mail.id, label, on]).map(|_| ())
    }

    /// Everything Gmail has on this mail, as of the change `history`. False when we know of a later one. What Gmail said yes to before the
    /// time `due` must show by now.
    pub fn truth(&mut self, step: &Transaction, labels: &[String], history: u64, due: i64, told: &mut Vec<Told>) -> Result<bool> {
        if history < self.history {
            return Ok(false);
        }
        let mut names = self.names(step)?;
        names.extend(labels.iter().cloned());
        let mut open = step.prepare_cached("SELECT label FROM changes WHERE mail = ?")?;
        names.extend(open.query_map([self.mail.id], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>>>()?);
        names.sort_unstable();
        names.dedup();
        for label in &names {
            let on = labels.contains(label);
            let row = change(step, self.mail.id, label)?;
            // So soon after the last of several calls this can still be how it was before them. That it looks like the wish proves nothing, and
            // a later look decides.
            if row.as_ref().is_some_and(|row| row.loose && row.at > 0 && row.at >= due && !row.done && row.want == on) {
                continue;
            }
            let Some(row) = row.filter(|row| row.at > 0 && row.at < due && !row.lost && !row.done && row.want != on) else {
                self.server(step, label, on)?;
                continue;
            };
            // Gmail said yes and did not do it.
            if row.tries + 1 < TRIES {
                step.prepare_cached("UPDATE changes SET server = ?3, at = 0, tries = tries + 1 WHERE mail = ?1 AND label = ?2")?.execute(params![self.mail.id, label, on])?;
            } else {
                step.prepare_cached("DELETE FROM changes WHERE mail = ? AND label = ?")?.execute(params![self.mail.id, label])?;
                self.show(step, label, on)?;
                told.push(Told { mail: self.mail.id, label: label.clone(), want: row.want });
            }
        }
        self.history = history;
        self.save(step)?;
        Ok(true)
    }
}

struct Change {
    want: bool,
    server: Option<bool>,
    done: bool,
    at: i64,
    lost: bool,
    tries: u32,
    /// Calls went out that may still show.
    loose: bool,
}

fn change(step: &Transaction, mail: u32, label: &str) -> Result<Option<Change>> {
    step.prepare_cached("SELECT want, server, done, at, lost, tries, again OR tries > 0 OR late_on + late_off > 0 FROM changes WHERE mail = ? AND label = ?")?.query_row(params![mail, label], |row| {
        Ok(Change { want: row.get(0)?, server: row.get(1)?, done: row.get(2)?, at: row.get(3)?, lost: row.get(4)?, tries: row.get(5)?, loose: row.get(6)? })
    }).optional()
}

/// One call: these labels on or off for these mails.
#[derive(Clone, Debug, Default)]
pub(crate) struct Send {
    pub mails: Vec<(u32, u64)>,
    pub labels: Vec<(String, bool)>,
    /// Until when an earlier lost call may arrive, for each mail and label.
    late: Vec<i64>,
}

fn late(on: bool) -> &'static str {
    if on { "late_on" } else { "late_off" }
}

/// What to send next: the oldest change, together with all mails that need the same.
pub(crate) fn next(step: &Transaction, account: u16, busy: &HashSet<u32>, single: &HashSet<u32>) -> Result<Option<Send>> {
    let mut open = step.prepare_cached(
        "SELECT c.mail, m.gmail, c.label, c.want FROM changes c JOIN mails m ON m.id = c.mail
         WHERE m.account = ? AND m.gmail > 0 AND c.done = 0 AND c.at = 0 AND (c.again OR c.server IS NOT c.want) ORDER BY c.number",
    )?;
    let mut rows = open.query([account])?;
    let mut mails: Vec<Send> = vec![];
    let mut place = std::collections::HashMap::new();
    while let Some(row) = rows.next()? {
        let mail: u32 = row.get(0)?;
        if busy.contains(&mail) {
            continue;
        }
        let n = *place.entry(mail).or_insert(mails.len());
        if n == mails.len() {
            mails.push(Send { mails: vec![(mail, row.get::<_, i64>(1)?.cast_unsigned())], ..Send::default() });
        }
        mails[n].labels.push((row.get(2)?, row.get(3)?));
    }
    for mail in &mut mails {
        mail.labels.sort_unstable();
    }
    let mut mails = mails.into_iter();
    let Some(mut send) = mails.next() else { return Ok(None) };
    let alone = |send: &Send| single.contains(&send.mails[0].0);
    if !alone(&send) {
        let same = mails.filter(|other| other.labels == send.labels && !alone(other)).map(|other| other.mails[0]);
        send.mails.extend(same.take(999));
    }
    Ok(Some(send))
}

impl Send {
    /// Before the call goes out: from here on it may have been carried out, even when the program ends now.
    pub fn begin(&mut self, step: &Transaction, now: i64) -> Result<()> {
        for (mail, _) in &self.mails {
            for (label, on) in &self.labels {
                let late = late(*on);
                let key = params![mail, label];
                self.late.push(step.prepare_cached(&format!("SELECT {late} FROM changes WHERE mail = ? AND label = ?"))?.query_row(key, |row| row.get(0))?);
                step.prepare_cached(&format!("UPDATE changes SET at = ?3, lost = 1, {late} = ?4 WHERE mail = ?1 AND label = ?2"))?.execute(params![mail, label, now, now + LATE])?;
            }
        }
        Ok(())
    }

    pub fn end(&self, step: &Transaction, end: End, now: i64) -> Result<()> {
        let mut before = self.late.iter();
        for (mail, _) in &self.mails {
            for (label, on) in &self.labels {
                let (late, before) = (late(*on), before.next().copied().unwrap_or(0));
                let until = if end == End::Lost { now + LATE } else { before };
                step.prepare_cached(&format!("UPDATE changes SET {late} = ?3 WHERE mail = ?1 AND label = ?2"))?.execute(params![mail, label, until])?;
                // The person may have clicked again meanwhile. Then `at` is 0 and stays so.
                step.prepare_cached("UPDATE changes SET at = ?3, lost = ?4 WHERE mail = ?1 AND label = ?2 AND want = ?5 AND at > 0 AND done = 0")?
                    .execute(params![mail, label, now, end != End::Answered, on])?;
            }
        }
        Ok(())
    }
}

/// All changes at Gmail up to the time `began` have been read.
pub(crate) fn settle(step: &Transaction, account: u16, began: i64, busy: &HashSet<u32>) -> Result<()> {
    let mut open = step.prepare_cached(
        "SELECT c.mail, c.label, c.server IS c.want FROM changes c JOIN mails m ON m.id = c.mail WHERE m.account = ?1 AND c.done = 0 AND c.at < ?2
         AND iif(c.server IS c.want, NOT c.again OR c.at > 0 AND c.at < ?2 - ?3, c.at > 0 AND c.lost)",
    )?;
    let open = open.query_map(params![account, began, SLOW], |row| Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?, row.get::<_, bool>(2)?)))?.collect::<Result<Vec<_>>>()?;
    for (mail, label, is_so) in open {
        if !busy.contains(&mail) {
            // Either it is so at Gmail, or the lost call was not carried out and is made again.
            let what = if is_so { "done = 1" } else { "at = 0" };
            step.prepare_cached(&format!("UPDATE changes SET {what} WHERE mail = ? AND label = ?"))?.execute(params![mail, label])?;
        }
    }
    let mine = "mail IN (SELECT id FROM mails WHERE account = ?1)";
    step.prepare_cached(&format!("UPDATE changes SET late_on = iif(late_on > ?2, late_on, 0), late_off = iif(late_off > ?2, late_off, 0) WHERE late_on + late_off > 0 AND {mine}"))?.execute(params![account, began])?;
    // A lost move to Trash or Spam that is still carried out also takes the mail out of the Inbox and its labels off, so these stay too.
    let moving = "mail IN (SELECT mail FROM changes WHERE label IN ('TRASH', 'SPAM') AND late_on > 0)";
    step.prepare_cached(&format!("DELETE FROM changes WHERE done = 1 AND late_on = 0 AND late_off = 0 AND NOT {moving} AND {mine}"))?.execute([account]).map(|_| ())
}

/// Changes at Gmail are read from now on, and some earlier ones never will be. So nothing that was read before proves that a change was made,
/// and what was sent gets its time to show once more before anyone looks.
pub(crate) fn unsure(step: &Transaction, account: u16, now: i64) -> Result<()> {
    let sent = "UPDATE changes SET server = NULL, at = iif(at > 0 OR done, ?2, 0), done = 0 WHERE mail IN (SELECT id FROM mails WHERE account = ?1)";
    step.execute(sent, params![account, now]).map(|_| ())
}

/// Mails with a change that Gmail said yes to, and that did not show up among its changes.
pub(crate) fn doubtful(step: &Transaction, account: u16, before: i64) -> Result<Vec<(u32, u64)>> {
    let mut open = step.prepare_cached(
        "SELECT DISTINCT c.mail, m.gmail FROM changes c JOIN mails m ON m.id = c.mail WHERE m.account = ? AND c.done = 0 AND c.at > 0 AND c.at < ? AND NOT c.lost AND c.server IS NOT c.want",
    )?;
    let mails = open.query_map(params![account, before], |row| Ok((row.get(0)?, row.get::<_, i64>(1)?.cast_unsigned())))?;
    mails.collect()
}

fn wait(step: &Transaction, mail: u32, until: u32) -> Result<()> {
    step.prepare_cached("INSERT INTO later VALUES (?1, ?2) ON CONFLICT DO UPDATE SET until = ?2")?.execute(params![mail, until]).map(|_| ())
}

impl Undo {
    /// Takes back what was done later, and then this.
    pub fn after(mut self, later: Self) -> Self {
        let first = std::mem::replace(&mut self.0, later.0);
        self.0.extend(first);
        self.1.extend(later.1);
        self
    }
}

/// Whether the labels of this account are folders, where the trash and a label shut each other out.
pub(crate) fn has_folders(step: &Transaction, account: u16) -> Result<bool> {
    step.prepare_cached("SELECT service != '' FROM accounts WHERE id = ?")?.query_row([account], |row| row.get(0))
}

impl Store {
    /// Does it for the person. Gives back the mails as they are now, and what takes it back.
    pub fn act(&mut self, mails: &[u32], action: Action, now: i64) -> Result<(Vec<Mail>, Undo)> {
        self.step(|step| {
            let (mut changed, mut undo) = (vec![], Undo::default());
            for (n, id) in mails.iter().enumerate() {
                let Some(mut mail) = by_id(step, *id)? else { continue };
                // Gmail takes no label on a draft, so a draft does not go to Trash there: it is deleted. Elsewhere Trash is a folder like others, and only what
                // would write the draft again has to stop.
                if action == Action::Trash && mail.mail.flags & (DRAFT | TRASH) == DRAFT {
                    let folders = has_folders(step, mail.mail.account)?;
                    let thrown = outbox::throw(step, mail.mail.account, "", mail.gmail, now, !folders)?;
                    let is_thrown = thrown.is_some();
                    undo.1.extend(thrown.map(|thrown| (*id, thrown)));
                    if !folders {
                        if is_thrown {
                            mail.hide(step, true)?;
                            changed.push(mail.mail);
                        }
                        continue;
                    }
                }
                let was = mail.names(step)?;
                let label = |number: u32| step.prepare_cached("SELECT gmail FROM labels WHERE id = ?")?.query_row([number], |row| row.get::<_, String>(0));
                // Out of Trash and Spam, into the Inbox or not.
                let own = [("SNOOZED".to_string(), false), ("BACK".to_string(), false)];
                let to = |trash, spam, inbox| [vec![("TRASH".into(), trash), ("SPAM".into(), spam), ("INBOX".into(), inbox)], own.to_vec()].concat();
                let place = |inbox| to(false, false, inbox);
                let mut wants = match action {
                    Action::Archive => place(false),
                    Action::Inbox => place(true),
                    // Who archives a mail still waits for the answer. Who throws it away does not.
                    Action::Trash => [to(true, false, false), vec![("WAITS".into(), false)]].concat(),
                    Action::Spam => [to(false, true, false), vec![("WAITS".into(), false)]].concat(),
                    Action::Read => vec![("UNREAD".into(), false), ("BACK".into(), false)],
                    Action::Unread => vec![("UNREAD".into(), true)],
                    Action::Pin | Action::Unpin => vec![("PINNED".into(), action == Action::Pin)],
                    Action::Move(into, from) => {
                        let mut wants = place(false);
                        wants.push((label(into)?, true));
                        if let Some(from) = from.filter(|from| *from != into) {
                            wants.push((label(from)?, false));
                        }
                        wants
                    }
                    Action::Snooze(until) => {
                        // The mails of a conversation follow each other, and its newest one stands for all of them.
                        let next = mails.get(n + 1).map(|next| by_id(step, *next)).transpose()?.flatten();
                        let last = next.is_none_or(|next| (next.mail.account, next.mail.thread) != (mail.mail.account, mail.mail.thread));
                        if last {
                            wait(step, *id, until)?;
                        }
                        vec![("INBOX".into(), false), ("BACK".into(), false), ("WAITS".into(), false), ("SNOOZED".into(), last)]
                    }
                    Action::Remind(until) => {
                        wait(step, *id, until)?;
                        vec![("BACK".into(), false), ("SNOOZED".into(), false), ("WAITS".into(), true)]
                    }
                    Action::Unremind => vec![("WAITS".into(), false)],
                    Action::Flag | Action::Unflag => vec![("STARRED".into(), action == Action::Flag)],
                    Action::Label(number) => vec![(label(number)?, true)],
                    Action::Unlabel(number) => vec![(label(number)?, false)],
                };
                if has_folders(step, mail.mail.account)? {
                    match action {
                        Action::Trash | Action::Spam => for number in &mail.mail.labels {
                            wants.push((label(*number)?, false));
                        },
                        Action::Label(_) => wants.extend([("TRASH".into(), false), ("SPAM".into(), false)]),
                        _ => {}
                    }
                }
                let mut back = vec![];
                for (label, on) in wants {
                    if mail.has(step, &label)? != on {
                        mail.click(step, &label, on, false)?;
                        back.push((label, !on));
                    }
                }
                if back.iter().any(|(label, back_on)| (label == "TRASH" || label == "SPAM") && !back_on) {
                    // On its way through Trash a mail can lose its labels, so all of them are wanted back.
                    back.extend(was.into_iter().filter(|label| !["TRASH", "SPAM", "INBOX", "SENT", "DRAFT"].contains(&label.as_str())).map(|label| (label, true)));
                }
                if back.is_empty() && matches!(action, Action::Remind(_)) {
                    // Another time for the same wait.
                    changed.push(mail.mail);
                } else if !back.is_empty() {
                    mail.save(step)?;
                    changed.push(mail.mail);
                    undo.0.push((*id, back));
                }
            }
            Ok((changed, undo))
        })
    }

    /// What was put off until now or before comes back into the Inbox as unread mail, and a mail that nobody has answered comes back with a mark. `seen`
    /// says until when the mail of an account is known here: an answer can lie at Gmail while this Mac slept. Also gives the time of the next one.
    pub fn back(&mut self, now: u32, seen: impl Fn(u16) -> i64) -> Result<(Vec<Mail>, Option<u32>)> {
        // Asked on every round, and nearly always with nothing to do.
        let first: Option<u32> = self.0.prepare_cached("SELECT min(until) FROM later")?.query_row([], |row| row.get(0))?;
        if first.is_none_or(|first| first > now) {
            return Ok((vec![], first));
        }
        self.step(|step| {
            let all = step.prepare_cached("SELECT mail, until, account, flags & 4096 AND NOT flags & 512 FROM later JOIN mails ON id = mail WHERE until <= ?")?
                .query_map([now], |row| Ok((row.get::<_, u32>(0)?, row.get::<_, u32>(1)?, row.get::<_, u16>(2)?, row.get::<_, bool>(3)?)))?.collect::<Result<Vec<_>>>()?;
            let mut due = vec![];
            for (id, until, account, waits) in all {
                // New mail has a rank below 0 until it is here.
                let coming = "SELECT EXISTS (SELECT 1 FROM unfetched WHERE account = ? AND rank < 0)";
                if !waits || seen(account) >= i64::from(until) && !step.prepare_cached(coming)?.query_row([account], |row| row.get::<_, bool>(0))? {
                    step.prepare_cached("DELETE FROM later WHERE mail = ?")?.execute([id])?;
                    due.push(id);
                }
            }
            let mut back = vec![];
            for id in due {
                let Some(mut mail) = by_id(step, id)?.filter(|mail| mail.mail.flags & (SNOOZED | WAITS) != 0) else { continue };
                // The person knows what they wrote themselves, so that is not unread.
                let unread = mail.mail.flags & (WAITS | UNREAD) != WAITS;
                for (label, on) in [("SNOOZED", false), ("WAITS", false), ("BACK", true), ("INBOX", true), ("UNREAD", unread)] {
                    if mail.has(step, label)? != on {
                        mail.click(step, label, on, false)?;
                    }
                }
                mail.save(step)?;
                back.push(mail.mail);
            }
            let next: Option<u32> = step.prepare_cached("SELECT min(until) FROM later")?.query_row([], |row| row.get(0))?;
            Ok((back, next.map(|next| next.max(now + 5))))
        })
    }

    /// Mail has come. What just went out begins to wait for its answer, and what has one waits no longer. Gives the mails that changed.
    pub fn answered(&mut self, new: &[Mail]) -> Result<Vec<Mail>> {
        // Asked for all mail that comes, and nearly always with nothing that waits.
        let any = "SELECT EXISTS (SELECT 1 FROM later) OR EXISTS (SELECT 1 FROM wait)";
        if new.is_empty() || !self.0.prepare_cached(any)?.query_row([], |row| row.get::<_, bool>(0))? {
            return Ok(vec![]);
        }
        self.step(|step| {
            let mut changed = vec![];
            let sent = step.prepare_cached("DELETE FROM wait WHERE EXISTS (SELECT 1 FROM mails WHERE mails.account = wait.account AND mails.gmail = wait.gmail) RETURNING account, gmail, until")?
                .query_map([], |row| Ok((row.get::<_, u16>(0)?, row.get::<_, i64>(1)?.cast_unsigned(), row.get::<_, u32>(2)?)))?.collect::<Result<Vec<_>>>()?;
            for (account, gmail, until) in sent {
                let Some(mut mail) = by_gmail(step, account, gmail)? else { continue };
                wait(step, mail.mail.id, until)?;
                mail.click(step, "WAITS", true, false)?;
                mail.save(step)?;
                changed.push(mail.mail);
            }
            for answer in new.iter().filter(|mail| mail.flags & (SENT | DRAFT | SPAM | TRASH) == 0) {
                let waiting = step.prepare_cached("SELECT id FROM later JOIN mails ON id = mail WHERE flags & 4096 AND account = ? AND thread = ? AND date <= ?")?
                    .query_map(params![answer.account, answer.thread.cast_signed(), answer.date], |row| row.get::<_, u32>(0))?.collect::<Result<Vec<_>>>()?;
                for id in waiting {
                    step.prepare_cached("DELETE FROM later WHERE mail = ?")?.execute([id])?;
                    let Some(mut mail) = by_id(step, id)? else { continue };
                    mail.click(step, "WAITS", false, false)?;
                    mail.save(step)?;
                    changed.push(mail.mail);
                }
            }
            Ok(changed)
        })
    }

    /// Gives the mails as they are now, and whether some draft could not be brought back any more.
    pub fn undo(&mut self, undo: &Undo, now: i64) -> Result<(Vec<Mail>, bool)> {
        self.step(|step| {
            let (mut changed, mut late) = (vec![], false);
            for (id, thrown) in &undo.1 {
                let back = outbox::bring_back(step, thrown, now)?;
                late |= !back;
                if let Some(mut mail) = by_id(step, *id)?.filter(|mail| back && mail.mail.flags & GONE != 0) {
                    mail.hide(step, false)?;
                    changed.push(mail.mail);
                }
            }
            for (id, back) in &undo.0 {
                let Some(mut mail) = by_id(step, *id)? else { continue };
                let places = ["TRASH", "SPAM", "INBOX"];
                let returns = back.iter().any(|(label, on)| !on && places[..2].contains(&label.as_str()));
                for (label, on) in back {
                    mail.click(step, label, *on, returns && !places.contains(&label.as_str()))?;
                }
                mail.save(step)?;
                changed.push(mail.mail);
            }
            Ok((changed, late))
        })
    }
}
