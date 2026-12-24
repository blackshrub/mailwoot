//! Everything a list needs to know about every mail, in memory: 36 to 50 bytes each, with its place in the conversation.
//!
//! There are no lists kept per folder that could fall out of step. A list is worked out from the mails when it is shown, which takes
//! under 3 milliseconds for 230,000 of them (`race/search`, 24 December 2026).
use std::collections::HashMap;
use std::hash::BuildHasher;

use crate::bits::Bits;
use crate::hash::Quick;

pub const UNREAD: u16 = 1;
pub const FLAGGED: u16 = 2;
pub const FILES: u16 = 4;
pub const INBOX: u16 = 8;
pub const SENT: u16 = 16;
pub const DRAFT: u16 = 32;
pub const TRASH: u16 = 64;
pub const SPAM: u16 = 128;
pub const PINNED: u16 = 256;
pub const SNOOZED: u16 = 512;
/// The time for which it was put off is over, and nobody has looked at it since.
pub const BACK: u16 = 1024;
/// The person waits for an answer to it.
pub const WAITS: u16 = 4096;
/// It says how to be taken off the list that it was sent to.
pub const LIST: u16 = 2048;
/// Deleted for good. Its number is never used again.
pub const GONE: u16 = 1 << 15;

#[derive(Clone, Debug, PartialEq)]
pub struct Mail {
    pub id: u32,
    pub account: u16,
    /// The conversation, as Gmail numbers it within the account.
    pub thread: u64,
    /// Seconds since 1970.
    pub date: u32,
    pub flags: u16,
    /// Numbers of the person's own labels, rising.
    pub labels: Vec<u32>,
}

/// Which mails belong to a place, such as the Inbox of one account.
#[derive(Clone, Copy, Debug)]
pub struct Filter {
    pub account: Option<u16>,
    pub label: Option<u32>,
    pub all: u16,
    pub none: u16,
    /// One flag that some mail of the conversation has, outside Trash and Spam. A line of a list is bold for an unread mail anywhere in its conversation, so
    /// whatever lists or counts the bold ones has to ask in the same way.
    pub near: u16,
    /// From this second on, and up to but not including the other.
    pub since: u32,
    pub before: u32,
}

impl Default for Filter {
    fn default() -> Self {
        Self { account: None, label: None, all: 0, none: GONE | TRASH | SPAM, near: 0, since: 0, before: u32::MAX }
    }
}

/// One line of a list: a conversation, shown by its newest mail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub mail: u32,
    pub count: u16,
    /// What any of its mails has.
    pub flags: u16,
    /// The number of the conversation. It stays when a newer mail comes, but may be another one after a restart.
    pub thread: u32,
}

/// Where the conversation of `was`, a row of an earlier list, is in `rows`.
pub fn place_of(was: Row, rows: &[Row]) -> Option<usize> {
    rows.iter().position(|row| row.mail == was.mail).or_else(|| rows.iter().position(|row| row.thread == was.thread))
}

pub(crate) const NONE: u32 = u32::MAX;

#[derive(Default)]
pub struct Index {
    /// Each mail is a line of its own, as if nobody ever answered anybody.
    apart: bool,
    account: Vec<u16>,
    date: Vec<u32>,
    flags: Vec<u16>,
    set: Vec<u32>,
    thread: Vec<u32>,
    /// The next older mail of the same conversation.
    older: Vec<u32>,
    /// The newest mail of each conversation.
    newest: Vec<u32>,
    /// What Gmail calls each conversation within its account.
    names: Vec<u64>,
    /// Finds a conversation by its name: its number stands at the first free place from where the hash of the name points to. A quarter of the places at
    /// least is free. A table of the library would keep the name and the account in each place as well, which is six times as much.
    places: Vec<u32>,
    /// All mails, oldest first.
    order: Vec<u32>,
    unsorted: bool,
    /// Each combination of labels is kept once. Mails have its number.
    sets: Vec<Vec<u32>>,
    set_numbers: HashMap<Vec<u32>, u32, Quick>,
}

/// Makes a list longer with a sixteenth to spare. By itself it would take twice the room, and most of a large one would stay empty.
fn stretch<T: Clone>(list: &mut Vec<T>, len: usize, with: T) {
    if len > list.capacity() {
        list.reserve_exact(len - list.len() + (len / 16).max(64));
    }
    list.resize(len, with);
}

fn grow<T: Clone>(list: &mut Vec<T>, one: T) {
    stretch(list, list.len() + 1, one);
}

impl Index {
    /// `apart` lists each mail by itself, not with its conversation.
    pub fn new(apart: bool) -> Self {
        Self { apart, ..Self::default() }
    }

    /// How many numbers are in use, which is the length that `Bits` need.
    pub fn len(&self) -> usize {
        self.flags.len()
    }

    pub fn is_empty(&self) -> bool {
        self.flags.is_empty()
    }

    /// Adds a mail, or changes the flags and labels of one that is known. Date and conversation of a mail never change.
    pub fn put(&mut self, mail: &Mail) {
        let n = mail.id as usize;
        let set = self.set_number(&mail.labels);
        if n < self.len() && self.thread[n] != NONE {
            (self.flags[n], self.set[n]) = (mail.flags, set);
            return;
        }
        if n >= self.len() {
            stretch(&mut self.account, n + 1, 0);
            stretch(&mut self.date, n + 1, 0);
            stretch(&mut self.flags, n + 1, GONE);
            stretch(&mut self.set, n + 1, 0);
            stretch(&mut self.thread, n + 1, NONE);
            stretch(&mut self.older, n + 1, NONE);
        }
        let thread = self.known(mail.account, if self.apart { mail.id.into() } else { mail.thread });
        (self.account[n], self.date[n], self.flags[n], self.set[n], self.thread[n]) = (mail.account, mail.date, mail.flags, set, thread);

        let key = |id: u32| (self.date[id as usize], id);
        let mut newer = NONE;
        let mut at = self.newest[thread as usize];
        while at != NONE && key(at) > key(mail.id) {
            newer = at;
            at = self.older[at as usize];
        }
        self.older[n] = at;
        if newer == NONE { self.newest[thread as usize] = mail.id } else { self.older[newer as usize] = mail.id }

        self.unsorted |= self.order.last().is_some_and(|last| key(*last) > key(mail.id));
        grow(&mut self.order, mail.id);
    }

    /// The number of a conversation, which is a new one when no mail of it was seen before. The account is that of its newest mail, so the caller has to put
    /// one in at once.
    fn known(&mut self, account: u16, name: u64) -> u32 {
        if self.places.len() * 3 <= self.names.len() * 4 {
            let more = (self.places.len() * 2).max(64);
            self.places = vec![NONE; more];
            for n in 0..self.names.len() as u32 {
                let at = self.search(self.account[self.newest[n as usize] as usize], self.names[n as usize], |_| false);
                self.places[at] = n;
            }
        }
        let is = |n: u32| self.names[n as usize] == name && self.account[self.newest[n as usize] as usize] == account;
        let at = self.search(account, name, is);
        if self.places[at] == NONE {
            self.places[at] = self.names.len() as u32;
            grow(&mut self.names, name);
            grow(&mut self.newest, NONE);
        }
        self.places[at]
    }

    /// Where the conversation stands in `places`, or the free place that it would get.
    fn search(&self, account: u16, name: u64, is: impl Fn(u32) -> bool) -> usize {
        let last = self.places.len() - 1;
        let mut at = Quick::default().hash_one((account, name)) as usize & last;
        while self.places[at] != NONE && !is(self.places[at]) {
            at = (at + 1) & last;
        }
        at
    }

    pub fn remove(&mut self, id: u32) {
        if let Some(flags) = self.flags.get_mut(id as usize) {
            *flags = GONE;
        }
    }

    pub fn flags(&self, id: u32) -> u16 {
        self.flags.get(id as usize).copied().unwrap_or(GONE)
    }

    pub fn account(&self, id: u32) -> u16 {
        self.account[id as usize]
    }

    /// The number that `Row::thread` has for the conversation of a mail.
    pub fn thread(&self, id: u32) -> u32 {
        self.thread[id as usize]
    }

    pub fn date(&self, id: u32) -> u32 {
        self.date[id as usize]
    }

    fn set_number(&mut self, labels: &[u32]) -> u32 {
        if let Some(n) = self.set_numbers.get(labels) {
            return *n;
        }
        let n = self.sets.len() as u32;
        self.sets.push(labels.into());
        self.set_numbers.insert(labels.into(), n);
        n
    }

    pub fn select(&self, filter: &Filter) -> Bits {
        // A flag that has to be there and must not be there is in no mail.
        if filter.all & filter.none != 0 {
            return Bits::new(self.len());
        }
        let holds: Vec<u8> = self.sets.iter().map(|set| u8::from(filter.label.is_none_or(|label| set.contains(&label)))).collect();
        let (asked, any_time) = (filter.all | filter.none, (filter.since, filter.before) == (0, u32::MAX));
        let long = filter.before.saturating_sub(filter.since);
        // Each question goes through all 64 mails by itself and without a choice between them, which takes a fraction of the time.
        let found = Bits::of(self.len(), |from, yes| {
            yes.iter_mut().zip(&self.flags[from..]).for_each(|(yes, flags)| *yes = u8::from(flags & asked == filter.all));
            if let Some(account) = filter.account {
                yes.iter_mut().zip(&self.account[from..]).for_each(|(yes, own)| *yes &= u8::from(*own == account));
            }
            if !any_time {
                yes.iter_mut().zip(&self.date[from..]).for_each(|(yes, date)| *yes &= u8::from(date.wrapping_sub(filter.since) < long));
            }
            if filter.label.is_some() {
                yes.iter_mut().zip(&self.set[from..]).for_each(|(yes, set)| *yes &= holds[*set as usize]);
            }
        });
        if filter.near == 0 { found } else { self.beside(&found, filter.near) }
    }

    /// What of `found` is in a conversation where some mail outside Trash and Spam has this flag. A step of its own, so that the other places do not
    /// pay for it.
    fn beside(&self, found: &Bits, flag: u16) -> Bits {
        let mut kept = Bits::new(self.len());
        self.select(&Filter { all: flag, ..Filter::default() }).each(|mail| self.along(mail, |one| if found.has(one) { kept.set(one) }));
        kept
    }

    /// Goes through the conversation of a mail, newest first.
    fn along(&self, mail: u32, mut f: impl FnMut(u32)) {
        let mut at = self.newest[self.thread[mail as usize] as usize];
        while at != NONE {
            f(at);
            at = self.older[at as usize];
        }
    }

    pub(crate) fn sort(&mut self) {
        if self.unsorted {
            let date = &self.date;
            // The order is nearly right already, which is when this sort is quick.
            self.order.sort_by_key(|id| (date[*id as usize], *id));
            self.unsorted = false;
        }
    }

    /// The mails that are wanted, newest first. The index has to be sorted.
    pub(crate) fn newest(&self, wanted: impl Fn(u32) -> bool) -> Vec<u32> {
        self.order.iter().rev().copied().filter(|id| wanted(*id)).collect()
    }

    /// The conversations that have a mail in `found`, the one with the newest mail first. Only mails in `shown` count towards a line:
    /// for a place those are all mails outside Trash and Spam, for Trash itself only the ones in it.
    pub fn rows(&mut self, found: &Bits, shown: &Bits) -> Vec<Row> {
        self.sort();
        const WANTED: u32 = u32::MAX - 1;
        let mut line = vec![NONE; self.newest.len()];
        found.each(|id| line[self.thread[id as usize] as usize] = WANTED);
        // No more than this many lines, so that the list never has to move while it grows.
        let mut rows: Vec<Row> = Vec::with_capacity(found.count().min(self.newest.len()));
        for id in self.order.iter().rev().filter(|id| shown.has(**id)) {
            let flags = self.flags[*id as usize];
            match &mut line[self.thread[*id as usize] as usize] {
                &mut NONE => {}
                at if *at == WANTED => {
                    *at = rows.len() as u32;
                    rows.push(Row { mail: *id, count: 1, flags, thread: self.thread[*id as usize] });
                }
                at => {
                    let row = &mut rows[*at as usize];
                    row.count = row.count.saturating_add(1);
                    row.flags |= flags;
                }
            }
        }
        rows
    }

    /// A place in one step.
    pub fn place(&mut self, filter: &Filter) -> Vec<Row> {
        let found = self.select(filter);
        let shown = if filter.none & (TRASH | SPAM) == TRASH | SPAM { self.select(&Filter::default()) } else { found.clone() };
        self.rows(&found, &shown)
    }

    /// How many conversations in the Inbox of each account have an unread mail. The place for unread mail lists exactly these.
    pub fn unread(&self) -> Vec<u32> {
        let mut counts = vec![0; self.account.iter().max().map_or(0, |last| usize::from(*last) + 1)];
        let unread = self.select(&Filter { all: UNREAD, ..Filter::default() });
        unread.each(|mail| {
            let (mut last, mut flags) = (NONE, 0);
            self.along(mail, |one| if self.flags[one as usize] & Filter::default().none == 0 {
                flags |= self.flags[one as usize];
                last = if unread.has(one) { one } else { last };
            });
            // One mail speaks for the whole conversation.
            if flags & INBOX != 0 && last == mail {
                counts[usize::from(self.account[mail as usize])] += 1;
            }
        });
        counts
    }

    /// All mails of the conversation that `id` is part of, newest first, the ones in Trash and Spam too.
    pub fn conversation(&self, id: u32) -> Vec<u32> {
        let mut mails = vec![];
        self.along(id, |one| if self.flags[one as usize] & GONE == 0 { mails.push(one) });
        mails
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Random mails and changes in random order, against lists worked out in the slowest and plainest way.
    #[test]
    fn lists_what_a_plain_look_lists() {
        for seed in 0..30u64 {
            let mut state = seed * 104_729 + 11;
            let mut random = |n: u64| {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (state >> 33) % n
            };
            // Where each mail is a line of its own, it may say any conversation that it likes.
            let apart = seed % 3 == 2;
            let mut index = Index::new(apart);
            let mut real: Vec<Option<Mail>> = vec![None; 300];
            for step in 0..900 {
                let id = random(300) as usize;
                let labels = [vec![], vec![3], vec![3, 8], vec![8]][random(4) as usize].clone();
                let flags = random(512) as u16;
                match &mut real[id] {
                    Some(_) if random(12) == 0 => {
                        real[id] = None;
                        index.remove(id as u32);
                        continue;
                    }
                    Some(mail) => (mail.flags, mail.labels) = (flags, labels),
                    // A number is used once, so a mail that is gone stays gone.
                    None if id < index.len() && index.thread[id] != NONE => continue,
                    empty => *empty = Some(Mail { id: id as u32, account: random(3) as u16, thread: if apart { id as u64 } else { random(60) }, date: 1000 + random(50) as u32, flags, labels }),
                }
                let mail = real[id].as_ref().unwrap();
                index.put(&Mail { thread: if apart { random(5) } else { mail.thread }, ..mail.clone() });
                if step % 60 != 0 {
                    continue;
                }
                let filter = Filter {
                    account: [None, Some(1)][random(2) as usize],
                    label: [None, None, Some(8)][random(3) as usize],
                    all: [0, INBOX, UNREAD | INBOX, TRASH][random(4) as usize],
                    near: [0, 0, UNREAD][random(3) as usize],
                    since: [0, 1020][random(2) as usize],
                    ..Filter::default()
                };
                let filter = if filter.all == TRASH { Filter { none: GONE | SPAM, ..filter } } else { filter };
                let near = |m: &Mail| real.iter().flatten().filter(|o| (o.account, o.thread) == (m.account, m.thread) && o.flags & (TRASH | SPAM) == 0).fold(0, |f, o| f | o.flags);
                let fits = |m: &&Mail, f: &Filter| {
                    m.flags & f.none == 0 && m.flags & f.all == f.all && f.account.is_none_or(|a| a == m.account)
                        && f.label.is_none_or(|l| m.labels.contains(&l)) && m.date >= f.since && near(m) & f.near == f.near
                };
                let shown = if filter.all == TRASH { filter } else { Filter::default() };
                let mut want: Vec<Row> = vec![];
                let mut seen = std::collections::HashSet::new();
                for hit in real.iter().flatten().filter(|m| fits(m, &filter)) {
                    if seen.insert((hit.account, hit.thread)) {
                        let all: Vec<&Mail> = real.iter().flatten().filter(|m| (m.account, m.thread) == (hit.account, hit.thread) && fits(m, &shown)).collect();
                        let newest = all.iter().max_by_key(|m| (m.date, m.id)).unwrap();
                        want.push(Row { mail: newest.id, count: all.len() as u16, flags: all.iter().fold(0, |f, m| f | m.flags), thread: index.thread[newest.id as usize] });
                    }
                }
                want.sort_by_key(|r| std::cmp::Reverse((real[r.mail as usize].as_ref().unwrap().date, r.mail)));
                assert_eq!(index.place(&filter), want, "seed {seed} step {step} {filter:?}");
                let unread: Vec<u32> = (0..3).map(|a| index.place(&Filter { account: Some(a), all: INBOX, ..Filter::default() }).iter().filter(|r| r.flags & UNREAD != 0).count() as u32).collect();
                assert_eq!(index.unread(), unread[..index.unread().len()]);
                let listed: Vec<u32> = (0..3).map(|a| index.place(&crate::place::Folder::Unread.filter(Some(a), 0)).len() as u32).collect();
                assert_eq!(listed, unread, "the number at an Inbox and the list of its unread mail");
                if let Some(row) = want.first() {
                    let first = real[row.mail as usize].as_ref().unwrap();
                    let mut mails: Vec<&Mail> = real.iter().flatten().filter(|m| (m.account, m.thread) == (first.account, first.thread)).collect();
                    mails.sort_by_key(|m| std::cmp::Reverse((m.date, m.id)));
                    assert_eq!(index.conversation(row.mail), mails.iter().map(|m| m.id).collect::<Vec<_>>());
                }
            }
        }
    }
}
