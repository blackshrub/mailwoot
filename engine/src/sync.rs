//! Keeps one account the same as Gmail, through the Gmail API.
//!
//! Nothing here touches the network or a clock. `next` gives the next call to make, `answer` takes what came back, and everything that must
//! survive is on disk before a call goes out. The program may end at any point and goes on from there. That also makes it possible to try it
//! thousands of times against an invented Gmail that loses answers.
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use rusqlite::{OptionalExtension, Result, Transaction, params};
use serde::Deserialize;

use crate::changes::{self, End, SLOW, Send, Shown, Told, by_gmail, by_id};
use crate::index::{DRAFT, GONE, Mail, SENT, TRASH};
use crate::message::{Message, number};
use crate::bring;
use crate::outbox::{self, Ask, Out, Post};
use crate::store::{self, Store};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

#[derive(Clone, Debug)]
pub struct Call {
    pub number: u64,
    pub method: Method,
    /// What follows `/gmail/v1/users/me/`.
    pub path: String,
    /// JSON.
    pub body: Option<String>,
    /// The mail that goes with it.
    pub raw: Option<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub enum Reply {
    Answer(u16, Vec<u8>),
    /// There was no connection, so Gmail never saw the call.
    Unsent,
    /// Anything may have happened: the connection broke or the answer took too long.
    Lost,
}

impl Reply {
    pub(crate) fn is_refused_for_now(&self) -> bool {
        match self {
            Self::Unsent | Self::Answer(401 | 429, _) => true,
            Self::Answer(403, body) => ["ateLimit", "uota"].iter().any(|word| String::from_utf8_lossy(body).contains(word)),
            _ => false,
        }
    }

    pub(crate) fn is_lost(&self) -> bool {
        matches!(self, Self::Lost | Self::Answer(500.., _))
    }
}

/// What a call is about, when it is one mail and not the whole account.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum About {
    Fetch(u64),
    Change(u32),
    Post(i64),
}

impl Job {
    fn about(&self) -> Vec<About> {
        match self {
            Self::Get(gmail, _) => vec![About::Fetch(*gmail)],
            Self::Together(all, _) => all.iter().copied().map(About::Fetch).collect(),
            Self::Look(mail) => vec![About::Change(*mail)],
            Self::Change(send) => send.mails.iter().map(|(mail, _)| About::Change(*mail)).collect(),
            Self::Post(out, _) => vec![About::Post(out.id)],
            _ => vec![],
        }
    }
}

/// What the lists and the person have to know.
#[derive(Debug, Default)]
pub struct News {
    /// Mails that are new or have other flags or labels.
    pub changed: Vec<Mail>,
    /// The ones among them that were not here before.
    pub new: Vec<u32>,
    /// The ones whose text, or how it begins, came after their head.
    pub filled: Vec<u32>,
    pub gone: Vec<u32>,
    pub told: Vec<Told>,
    pub posts: Vec<Post>,
    /// The person's own labels have other names, or there are more or fewer of them.
    pub labels: bool,
}

enum Job {
    Profile,
    Labels,
    List,
    Compare,
    Pass,
    /// A mail, whole or only its head.
    Get(u64, bool),
    /// These mails of one conversation, all in one answer.
    Together(Vec<u64>, bool),
    Look(u32),
    Change(Send),
    Post(Box<Out>, Ask),
    /// Mail from other programs: whether it is there already, on its way, and a label for it.
    Known(i64),
    Bring(i64),
    Name,
}

/// Gmail allows 6,000 of its units in a minute for each account, whether they are spent at once or one by one. Whoever asks for more is refused
/// and loses more time than they won. These two stay below that, also when a call arrives a little later than the one before it.
const UNITS: f64 = 5_900.0;
const MINUTE: i64 = 61_000;
/// Fetching in the background stops at this rest, so that the person never waits for it.
const SPARE: f64 = 1_000.0;
/// What the dearest call costs. With less than this left nothing is sent or fetched. Only the question whether there is new mail still goes out, because
/// it costs two units, and it may use a part of what is kept below the limit of Gmail.
const DEAREST: f64 = 100.0;
const LEAST: f64 = -50.0;
/// Answers with whole mails on their way at the same time, and so many of them with a whole conversation, because those can be large.
const FETCHES: usize = 8;
const TALKS: usize = 2;
/// The office fetches many of them with one command, so it hears of them at once.
const MANY_AT_ONCE: usize = 64;
/// A whole mail costs 60 units and its head 20. A conversation costs as much as two of its mails, so from three on it is the cheaper one.
const MANY: i64 = 3;
/// The same for mails from other programs, and so many bytes of them. A larger one goes alone.
const UPS: usize = 4;
const LOAD: u64 = 8 << 20;
/// A new account begins with the newest mails of the Inbox, and only then all mails are listed. So many are on one page of Gmail.
const FRONT: &str = "inbox";
const AHEAD: i64 = 500;
/// After so many of their heads come the texts of the first ones, because those are opened first. All of it fits into the first minute.
const SCREENS: i64 = 100;
const SOON: i64 = 40;
/// First comes the head of every mail, which is all that a list shows and a third of the price. The text of a mail that keeps it here has the rank
/// of its head and this. Whoever opens the mail before gets it at once.
pub(crate) const TEXT: i64 = 1 << 60;
/// An old mail whose head came without its first words is fetched whole for them, after everything else.
pub(crate) const LAST: i64 = 1 << 61;
/// After all mails are listed, the old ones that have files are. This stands before the page where that goes on.
const FILED: &str = "files:";
/// Everything has to be compared with Gmail.
const COMPARE: &str = "compare";
/// The same, and the old mails that have files are not all known yet. They are listed again after it.
const COMPARE_FILES: &str = "compare files";
/// What is asked of a mail whose text stays at Gmail.
const HEAD: &str = "format=metadata&metadataHeaders=From&metadataHeaders=To&metadataHeaders=Cc&metadataHeaders=Bcc&metadataHeaders=Subject\
    &metadataHeaders=List-Unsubscribe&metadataHeaders=List-Unsubscribe-Post&metadataHeaders=List-Id&metadataHeaders=Authentication-Results";
/// Changes are read again from so long ago, in milliseconds, in case Gmail shows one late.
const MARGIN: i64 = 120_000;
/// So often all mails and labels are compared with Gmail, in case a change was never reported.
const CHECK: i64 = 86_400_000;
/// So long after a mail was sent, a part of Gmail may not know it yet. It is here since Gmail took it.
const YOUNG: i64 = 600_000;

pub struct Sync {
    account: u16,
    /// Our own `imap::office` answers and not Gmail. It has no limits, takes many questions at once, and says at once and truly what changed.
    direct: bool,
    /// How often to ask for changes, in milliseconds.
    pub every: i64,
    calls: u64,
    open: HashMap<u64, Job>,
    /// Mails and posts that a call is about right now, and mails that need a call of their own.
    busy: HashSet<u32>,
    posting: Vec<i64>,
    single: HashSet<u32>,
    /// Mails from other programs that go up now, with their sizes, and how long to leave Gmail alone with the next ones. Gmail takes only so
    /// much in a day, and the rest of the mail does not have to wait for that.
    bringing: HashMap<i64, u64>,
    bring_after: i64,
    bring_troubles: u32,
    fetching: HashSet<u64>,
    /// What got no answer, how often in a row, and until when it rests. One mail that Gmail cannot give must not hold up all the others.
    failed: HashMap<About, (u32, i64)>,
    /// The first listing names the newest mails first. From this rank on they are too old for their text to stay here.
    edge: Option<i64>,
    /// What is left of this minute's units, and when the ones of the last minute were spent.
    units: f64,
    spent: VecDeque<(i64, f64)>,
    now: i64,
    /// Nothing is waiting until then, as long as the store has had no more writes than this.
    idle: (i64, u64),
    /// After trouble nothing is sent until then.
    quiet_until: i64,
    troubles: u32,
    /// The calls up to this one were on their way when the last trouble came.
    troubled: u64,
    pass: Pass,
    compare: Option<Compare>,
    labels_known: bool,
    /// When Gmail last said what had changed, and nothing was left to read.
    pub checked: i64,
    pub news: News,
}

/// Reading what changed at Gmail, page by page.
#[derive(Default)]
struct Pass {
    due: i64,
    began: i64,
    page: Option<String>,
    top: u64,
    underway: bool,
    /// When a pass began and how far Gmail was then.
    marks: VecDeque<(i64, u64)>,
}

/// Every mail of the account at Gmail, for the case that its record of changes no longer reaches back far enough.
struct Compare {
    began: i64,
    /// Changes up to here were surely readable when this began. A mail that changed after it is fetched instead.
    from: u64,
    labels: Vec<String>,
    /// 0 for the list of all mails, then one for each label.
    step: usize,
    page: Option<String>,
    /// Each with its conversation.
    all: BTreeMap<u64, u64>,
    has: HashMap<u64, Vec<String>>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Page<'a> {
    #[serde(borrow)]
    messages: Vec<Message<'a>>,
    next_page_token: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Changes<'a> {
    #[serde(borrow)]
    history: Vec<Record<'a>>,
    next_page_token: Option<String>,
    history_id: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Record<'a> {
    id: String,
    #[serde(borrow)]
    messages_added: Vec<Entry<'a>>,
    messages_deleted: Vec<Entry<'a>>,
    labels_added: Vec<Entry<'a>>,
    labels_removed: Vec<Entry<'a>>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Entry<'a> {
    #[serde(borrow)]
    message: Message<'a>,
    label_ids: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Labels {
    labels: Vec<Label>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Label {
    id: String,
    name: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Profile {
    history_id: String,
}

fn read<'a, T: Default + Deserialize<'a>>(body: &'a [u8]) -> Option<T> {
    serde_json::from_slice(body).ok()
}

/// Puts a mail on the list of what to fetch. A lower rank comes first. `thread` is its conversation, or 0 when that is not known.
pub(crate) fn fetch(step: &Transaction, account: u16, gmail: u64, rank: i64, thread: u64) -> Result<()> {
    step.prepare_cached("INSERT INTO unfetched VALUES (?, ?, ?, ?, 0) ON CONFLICT DO UPDATE SET rank = min(rank, excluded.rank), thread = max(thread, excluded.thread)")?
        .execute(params![account, gmail.cast_signed(), rank, thread.cast_signed()]).map(|_| ())
}

/// From now on this mail is fetched without the others of its conversation.
fn alone(step: &Transaction, account: u16, gmail: u64) -> Result<()> {
    step.prepare_cached("UPDATE unfetched SET thread = 0 WHERE account = ? AND gmail = ?")?.execute(params![account, gmail.cast_signed()]).map(|_| ())
}

fn fetched(step: &Transaction, account: u16, gmail: u64) -> Result<()> {
    step.prepare_cached("DELETE FROM unfetched WHERE account = ? AND gmail = ?")?.execute(params![account, gmail.cast_signed()]).map(|_| ())
}

/// Gmail says that the mail no longer exists. Besides a draft that is written anew, this is the only way for a mail to leave the store.
pub(crate) fn gone(step: &Transaction, account: u16, gmail: u64, news: &mut News) -> Result<()> {
    fetched(step, account, gmail)?;
    if outbox::is_changing(step, account, gmail)? {
        return Ok(());
    }
    if let Some(mail) = by_gmail(step, account, gmail)? {
        step.prepare_cached("DELETE FROM mails WHERE id = ?")?.execute([mail.mail.id])?;
        news.gone.push(mail.mail.id);
    }
    Ok(())
}

impl Sync {
    pub fn new(account: u16) -> Self {
        Self {
            account, direct: false, every: 5_000, calls: 0, open: HashMap::new(), busy: HashSet::new(), posting: vec![], single: HashSet::new(), bringing: HashMap::new(), bring_after: 0, bring_troubles: 0, fetching: HashSet::new(), failed: HashMap::new(), edge: None, units: UNITS,
            spent: VecDeque::new(), now: 0, idle: (0, 0), quiet_until: 0, troubles: 0, troubled: 0, pass: Pass::default(), compare: None, labels_known: false, checked: 0, news: News::default(),
        }
    }

    /// For an account at another mail service.
    pub fn direct(account: u16) -> Self {
        Self { direct: true, ..Self::new(account) }
    }

    /// Something may have changed: ask Gmail now. Also ends the wait after trouble, for when the Mac wakes up or the network comes back.
    /// The labels are read again.
    /// So many calls in a row had no answer.
    pub fn troubles(&self) -> u32 {
        self.troubles
    }

    pub fn relabel(&mut self) {
        self.labels_known = false;
    }

    pub fn poke(&mut self) {
        (self.pass.due, self.quiet_until, self.troubles, self.idle) = (0, 0, 0, (0, 0));
        self.failed.values_mut().filter(|(_, until)| *until > 0).for_each(|(_, until)| *until = 1);
    }

    /// Forgets the calls underway, for after a disk error. Their answers are ignored when they still come.
    pub fn again(&mut self) {
        *self = Self { direct: self.direct, every: self.every, calls: self.calls, units: self.units, spent: std::mem::take(&mut self.spent), ..Self::new(self.account) };
    }

    /// When to call `next` again if nothing comes in and nobody clicks. Asked after `next` had nothing more to do.
    pub fn until(&self, now: i64) -> i64 {
        let until = self.quiet_until.max(self.idle.0);
        if until > now { until } else { now + 1_000 }
    }

    /// The next call to make now, or none. Call it until there is none, and again after each answer, after a click, and at `until`.
    pub fn next(&mut self, store: &mut Store, now: i64) -> Result<Option<Call>> {
        if now + MINUTE < self.now {
            // The clock was ahead and is set right. What waits for its old time would wait until that comes again.
            self.poke();
        }
        self.now = now;
        while let Some((_, units)) = self.spent.pop_front_if(|(at, _)| *at <= now - MINUTE || *at > now) {
            self.units += units;
        }
        self.rested(now);
        if now < self.quiet_until || self.units < LEAST || now < self.idle.0 && store.writes() == self.idle.1 {
            return Ok(None);
        }
        let (history, mut listing, checked): (i64, Option<String>, i64) =
            store.0.prepare_cached("SELECT history, listing, checked FROM accounts WHERE id = ?")?.query_row([self.account], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        let short = self.units < DEAREST;
        if !short {
            if let Some(call) = self.next_post(store, now)? {
                return Ok(Some(call));
            }
            if let Some(call) = self.next_change(store, now)? {
                return Ok(Some(call));
            }
        }
        if history == 0 {
            let first = !self.open.values().any(|job| matches!(job, Job::Profile));
            return Ok(first.then(|| self.call(Job::Profile, 5.0, Method::Get, "profile".into(), None)));
        }
        if !self.pass.underway && (self.pass.page.is_some() || now >= self.pass.due) {
            if self.pass.page.is_none() {
                self.pass.began = now;
            }
            self.pass.underway = true;
            let page = self.pass.page.as_ref().map_or(String::new(), |page| format!("&pageToken={page}"));
            return Ok(Some(self.call(Job::Pass, 2.0, Method::Get, format!("history?startHistoryId={history}&maxResults=500{page}"), None)));
        }
        if short {
            return Ok(None);
        }
        if !self.labels_known {
            self.labels_known = true;
            return Ok(Some(self.call(Job::Labels, 1.0, Method::Get, "labels".into(), None)));
        }
        let due = self.due(now);
        let doubtful = store.step(|step| changes::doubtful(step, self.account, due))?;
        if let Some((mail, gmail)) = doubtful.into_iter().find(|(mail, _)| !self.busy.contains(mail) && self.failed.get(&About::Change(*mail)).is_none_or(|(_, until)| *until == 0)) {
            self.busy.insert(mail);
            return Ok(Some(self.call(Job::Look(mail), 20.0, Method::Get, format!("messages/{gmail:x}?format=minimal"), None)));
        }
        if listing.is_none() && now >= checked {
            store.step(|step| step.execute("UPDATE accounts SET listing = ? WHERE id = ?", params![COMPARE, self.account]).map(|_| ()))?;
            listing = Some(COMPARE.into());
        }
        let is_listed = listing.as_ref().is_none_or(|listing| listing.starts_with(COMPARE));
        if let Some(listing) = listing
            && !self.open.values().any(|job| matches!(job, Job::List | Job::Compare))
            && let Some(call) = self.next_listing(store, &listing, history.cast_unsigned(), now)?
        {
            return Ok(Some(call));
        }
        if let Some(call) = self.next_bring(store, now)? {
            return Ok(Some(call));
        }
        let underway = self.open.values().filter(|job| matches!(job, Job::Get(..) | Job::Together(..))).count();
        if underway >= if self.direct { MANY_AT_ONCE } else { FETCHES } {
            return Ok(None);
        }
        // One more than are on their way, so that there is one that is not, if there is any.
        let waiting = |from: i64| {
            let mut waiting = store.0.prepare_cached("SELECT gmail, rank, thread, files FROM unfetched WHERE account = ? AND rank >= ? ORDER BY rank LIMIT ?")?;
            let waiting = waiting.query_map(params![self.account, from, self.fetching.len() as i64 + 1], |row| Ok((row.get::<_, i64>(0)?.cast_unsigned(), row.get::<_, i64>(1)?, row.get::<_, i64>(2)?, row.get::<_, bool>(3)?)))?.collect::<Result<Vec<_>>>()?;
            Ok::<_, rusqlite::Error>(waiting.into_iter().find(|(gmail, ..)| !self.fetching.contains(gmail)))
        };
        let edge = self.edge.unwrap_or(TEXT);
        let mut first = waiting(i64::MIN)?;
        // The texts of the last weeks come before the heads of old mail.
        if let Some((_, head, ..)) = first && (SCREENS + 1..TEXT).contains(&head) {
            first = waiting(TEXT)?.filter(|(_, rank, ..)| if head < edge { *rank <= TEXT + SOON } else { *rank < LAST }).or(first);
        }
        if first.is_none() && self.open.is_empty() {
            let until = self.pass.due.min(checked);
            let busy = format!("SELECT EXISTS (SELECT 1 FROM changes) OR EXISTS (SELECT 1 FROM outbox WHERE {}) OR EXISTS (SELECT 1 FROM bring WHERE step <= {})", outbox::WAITING, bring::GOING);
            if !store.0.prepare_cached(&busy)?.query_row([until], |row| row.get::<_, bool>(0))? {
                self.idle = (until, store.writes());
            }
        }
        let Some((gmail, rank, thread, files)) = first.filter(|(_, rank, ..)| *rank < 0 || self.units > SPARE) else { return Ok(None) };
        // New mail comes with its text. The names of files are only in the whole mail.
        let is_whole = |rank: i64, files: bool| files || !(-store::WANTED..TEXT).contains(&rank);
        let whole = is_whole(rank, files);
        let (kind, price) = if whole { ("format=full", 60.0) } else { (HEAD, 20.0) };
        // Which of the old ones have files is known at the end of the listing.
        if !whole && rank >= edge && !is_listed {
            return Ok(None);
        }
        // Whoever waits for a mail gets it alone, which is the smaller answer.
        if rank >= 0 && thread != 0 && !self.direct {
            let mut others = store.0.prepare_cached("SELECT gmail, rank, files FROM unfetched WHERE account = ? AND thread = ? AND rank < ?")?;
            let others = others.query_map(params![self.account, thread, i64::MAX], |row| Ok((row.get::<_, i64>(0)?.cast_unsigned(), is_whole(row.get(1)?, row.get(2)?))))?.collect::<Result<Vec<_>>>()?;
            let others: Vec<u64> = others.into_iter().filter(|(gmail, same)| *same == whole && !self.fetching.contains(gmail)).map(|(gmail, _)| gmail).collect();
            if others.len() as i64 >= MANY {
                if whole && self.open.values().filter(|job| matches!(job, Job::Together(_, true))).count() >= TALKS {
                    return Ok(None);
                }
                self.fetching.extend(&others);
                return Ok(Some(self.call(Job::Together(others, whole), 2.0 * price, Method::Get, format!("threads/{thread:x}?{kind}"), None)));
            }
        }
        self.fetching.insert(gmail);
        Ok(Some(self.call(Job::Get(gmail, whole), price, Method::Get, format!("messages/{gmail:x}?{kind}"), None)))
    }

    /// Lets go of what has rested long enough. How often it failed is kept until it works.
    fn rested(&mut self, now: i64) {
        let (fetching, posting) = (&mut self.fetching, &mut self.posting);
        for (about, (_, until)) in self.failed.iter_mut().filter(|(_, (_, until))| (1..=now).contains(until)) {
            *until = 0;
            match about {
                About::Fetch(gmail) => _ = fetching.remove(gmail),
                About::Post(id) => posting.retain(|one| one != id),
                About::Change(_) => {}
            }
        }
    }

    /// What Gmail said yes to before this time must show by now: it had time to, and all changes were read since.
    fn due(&self, now: i64) -> i64 {
        self.pass.marks.back().map_or(0, |(began, _)| *began).min(now - SLOW)
    }

    /// The person had something fetched, which Gmail counts with the rest.
    pub fn spend(&mut self, units: f64, now: i64) {
        if self.direct {
            return;
        }
        self.units -= units;
        self.spent.push_back((now, units));
    }

    fn call(&mut self, job: Job, units: f64, method: Method, path: String, body: Option<String>) -> Call {
        self.spend(units, self.now);
        self.calls += 1;
        self.open.insert(self.calls, job);
        Call { number: self.calls, method, path, body, raw: None }
    }

    fn next_post(&mut self, store: &mut Store, now: i64) -> Result<Option<Call>> {
        let made = store.step(|step| {
            let Some((out, ask)) = outbox::next(step, self.account, &self.posting, now, &mut self.news)? else { return Ok(None) };
            let call = out.begin(step, &ask, now)?;
            Ok(Some((out, ask, call)))
        })?;
        Ok(made.map(|(out, ask, (method, path, body, raw))| {
            self.posting.push(out.id);
            let units = match method { Method::Post => 100.0, Method::Put => 15.0, _ => 10.0 };
            Call { raw, ..self.call(Job::Post(Box::new(out), ask), units, method, path, body) }
        }))
    }

    fn next_change(&mut self, store: &mut Store, now: i64) -> Result<Option<Call>> {
        let resting = self.failed.iter().filter_map(|(about, (_, until))| if let About::Change(mail) = about && *until > 0 { Some(*mail) } else { None });
        let busy = &self.busy.iter().copied().chain(resting).collect();
        let send = store.step(|step| {
            let mut send = changes::next(step, self.account, busy, &self.single)?;
            if let Some(send) = &mut send {
                send.begin(step, now)?;
            }
            Ok(send)
        })?;
        let Some(send) = send else { return Ok(None) };
        self.busy.extend(send.mails.iter().map(|(mail, _)| mail));
        let names = |on: bool| serde_json::json!(send.labels.iter().filter(|(_, want)| *want == on).map(|(label, _)| label).collect::<Vec<_>>());
        let labels = format!(r#""addLabelIds":{},"removeLabelIds":{}"#, names(true), names(false));
        Ok(Some(if let [(_, gmail)] = send.mails[..] {
            self.call(Job::Change(send), 5.0, Method::Post, format!("messages/{gmail:x}/modify"), Some(format!("{{{labels}}}")))
        } else {
            let ids: Vec<String> = send.mails.iter().map(|(_, gmail)| format!("\"{gmail:x}\"")).collect();
            self.call(Job::Change(send), 50.0, Method::Post, "messages/batchModify".into(), Some(format!(r#"{{"ids":[{}],{labels}}}"#, ids.join(","))))
        }))
    }

    /// A mail from another program is looked for at Gmail before it goes up, so that doing it again brings nothing twice.
    fn next_bring(&mut self, store: &mut Store, now: i64) -> Result<Option<Call>> {
        if now < self.bring_after || self.units < SPARE || self.bringing.len() >= UPS || self.open.values().any(|job| matches!(job, Job::Name)) {
            return Ok(None);
        }
        let (account, busy, load) = (self.account, self.bringing.keys().copied().collect(), self.bringing.values().sum::<u64>());
        enum Up {
            Ask(i64, String),
            Label(String),
            Mail(i64, u64, String, Vec<u8>),
        }
        let up = store.step(|step| loop {
            let Some((id, at, found, labels)) = bring::next(step, account, &busy)? else { return Ok(None) };
            if at != bring::NEW {
                return Ok(Some(Up::Ask(id, found.marker)));
            }
            if load > 0 && load + found.long > LOAD {
                return Ok(None);
            }
            let mut ids = vec![];
            for (name, own) in bring::names(&labels) {
                match bring::label(step, account, &name)? {
                    Some(id) => ids.extend(own.then_some(id)),
                    None => return Ok(Some(Up::Label(name))),
                }
            }
            ids.extend(found.flagged.then(|| "STARRED".into()));
            match found.raw() {
                Ok(raw) => {
                    bring::set(step, id, bring::GOING)?;
                    return Ok(Some(Up::Mail(id, found.long, serde_json::json!({ "labelIds": ids }).to_string(), raw)));
                }
                // The file is gone or is another one now.
                Err(_) => bring::set(step, id, bring::FAILED)?,
            }
        })?;
        Ok(up.map(|up| match up {
            Up::Ask(id, marker) => {
                self.bringing.insert(id, 0);
                self.call(Job::Known(id), 5.0, Method::Get, format!("messages?maxResults=1&q=rfc822msgid:{}", outbox::in_address(&marker)), None)
            }
            Up::Label(name) => self.call(Job::Name, 5.0, Method::Post, "labels".into(), Some(serde_json::json!({ "name": name }).to_string())),
            Up::Mail(id, long, body, raw) => {
                self.bringing.insert(id, long);
                Call { raw: Some(raw), ..self.call(Job::Bring(id), 25.0, Method::Post, "messages?internalDateSource=dateHeader".into(), Some(body)) }
            }
        }))
    }

    /// The first time all mails are listed page by page, and what is on a page is fetched meanwhile. To compare, the mails of each label are
    /// listed too, which tells the labels of every mail without fetching it.
    fn next_listing(&mut self, store: &mut Store, listing: &str, history: u64, now: i64) -> Result<Option<Call>> {
        const LIST: &str = "messages?maxResults=500&includeSpamTrash=true";
        if let Some(page) = listing.strip_prefix(FILED) {
            // A week more than needed, because Gmail counts days in its own way.
            let before = now / 1000 - i64::from(store::RECENT) + 7 * 86_400;
            let page = if page.is_empty() { String::new() } else { format!("&pageToken={page}") };
            return Ok(Some(self.call(Job::List, 5.0, Method::Get, format!("{LIST}&q=has:attachment%20before:{before}{page}"), None)));
        }
        if listing == FRONT {
            return Ok(Some(self.call(Job::List, 5.0, Method::Get, format!("messages?maxResults={AHEAD}&labelIds=INBOX"), None)));
        }
        if !listing.starts_with(COMPARE) {
            let page = if listing.is_empty() { String::new() } else { format!("&pageToken={listing}") };
            return Ok(Some(self.call(Job::List, 5.0, Method::Get, format!("{LIST}{page}"), None)));
        }
        if self.compare.is_none() {
            let mut known = store.0.prepare_cached("SELECT gmail FROM labels WHERE account = ?")?;
            let mut labels = known.query_map([self.account], |row| row.get(0))?.collect::<Result<Vec<String>>>()?;
            labels.extend(changes::FLAGS.map(|(name, _)| name.into()));
            self.compare = Some(Compare { began: now, from: history, labels, step: 0, page: None, all: BTreeMap::new(), has: HashMap::new() });
        }
        let Some(compare) = &self.compare else { return Ok(None) };
        let label = if compare.step == 0 { String::new() } else { format!("&labelIds={}", compare.labels[compare.step - 1]) };
        let page = compare.page.as_ref().map_or(String::new(), |page| format!("&pageToken={page}"));
        Ok(Some(self.call(Job::Compare, 5.0, Method::Get, format!("{LIST}{label}{page}"), None)))
    }

    /// Whether Gmail does not know a mail that was only just sent. That says nothing about the mail, so it is asked again a little later.
    fn is_early(&self, store: &mut Store, job: &Job, reply: &Reply, now: i64) -> Result<bool> {
        if !matches!(reply, Reply::Answer(404, _)) {
            return Ok(false);
        }
        let mail = store.step(|step| match job {
            Job::Get(gmail, _) => by_gmail(step, self.account, *gmail),
            Job::Look(mail) => by_id(step, *mail),
            Job::Change(send) if send.mails.len() == 1 => by_id(step, send.mails[0].0),
            _ => Ok(None),
        })?;
        Ok(mail.is_some_and(|one| one.mail.flags & (SENT | DRAFT) == SENT && i64::from(one.mail.date) * 1000 > now - YOUNG))
    }

    /// Takes the answer to a call. Whoever made the call says `Lost` when none came for a minute.
    pub fn answer(&mut self, store: &mut Store, number: u64, reply: &Reply, now: i64) -> Result<()> {
        let Some(job) = self.open.remove(&number) else { return Ok(()) };
        if matches!(job, Job::Known(_) | Job::Bring(_) | Job::Name) {
            return self.brought(store, &job, reply, now);
        }
        // One that fails again says something about itself, and the first time about the account.
        let early = self.is_early(store, &job, reply, now)?;
        let reply = if early { &Reply::Lost } else { reply };
        let (about, lost) = (job.about(), reply.is_lost());
        let own = early || lost && about.iter().any(|one| self.failed.contains_key(one));
        // Calls that are on their way together fail together. That is one trouble, and what came through beside it does not end it.
        if number > self.troubled && !own {
            if lost || reply.is_refused_for_now() {
                // Half a second, one, two, and so on up to a minute.
                self.quiet_until = now + (500 << self.troubles.min(7)).min(60_000);
                (self.troubles, self.troubled) = (self.troubles + 1, self.calls);
            } else {
                self.troubles = 0;
            }
        }
        self.done(store, job, reply, now)?;
        for one in about {
            if lost {
                let times = self.failed.get(&one).map_or(0, |(times, _)| *times);
                let most = if matches!(one, About::Fetch(_)) { 3_600_000 } else { 60_000 };
                self.failed.insert(one, (times + 1, now + (500 << times.min(13)).min(most)));
                match one {
                    About::Fetch(gmail) => _ = self.fetching.insert(gmail),
                    About::Post(id) => self.posting.push(id),
                    // One of many can be the reason.
                    About::Change(mail) if own => _ = self.single.insert(mail),
                    About::Change(_) => {}
                }
            } else if !reply.is_refused_for_now() {
                self.failed.remove(&one);
            }
        }
        Ok(())
    }

    fn done(&mut self, store: &mut Store, job: Job, reply: &Reply, now: i64) -> Result<()> {
        match job {
            Job::Change(send) => {
                self.busy.retain(|mail| !send.mails.iter().any(|(sent, _)| sent == mail));
                let end = match reply {
                    Reply::Answer(200..300, _) => End::Answered,
                    reply if reply.is_lost() => End::Lost,
                    _ => End::Refused,
                };
                // One of many can be the reason for a no. Alone, a look tells what is the matter with it.
                let refused = matches!(reply, Reply::Answer(400..500, _)) && !reply.is_refused_for_now();
                let alone = refused && send.mails.len() == 1;
                if refused {
                    self.single.extend(send.mails.iter().map(|(mail, _)| mail));
                }
                self.pass.due = now;
                store.step(|step| send.end(step, if alone { End::Answered } else { end }, now))
            }
            Job::Post(out, ask) => {
                self.posting.retain(|id| *id != out.id);
                let (id, mail, gone_there) = (out.id, out.mail, ask == Ask::Remove && matches!(reply, Reply::Answer(200 | 204 | 404, _)));
                let news = store.step(|step| {
                    let news = out.answer(step, &ask, reply, now, &mut self.news)?;
                    let row: Option<(bool, i64)> = step.prepare_cached("SELECT wish = 2, mail FROM outbox WHERE id = ?")?.query_row([id], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
                    let is_hidden = |mail: &Shown| mail.mail.flags & GONE != 0;
                    match row {
                        // Gmail tells it with the next changes. Nobody has to wait for that.
                        _ if gone_there => if by_gmail(step, self.account, mail)?.is_some_and(|mail| is_hidden(&mail)) {
                            gone(step, self.account, mail, &mut self.news)?;
                        },
                        // The mail of a draft that was thrown away while it was still being saved can be here by now.
                        Some((true, gmail)) if gmail != 0 => if let Some(mut mail) = by_gmail(step, self.account, gmail.cast_unsigned())?.filter(|mail| !is_hidden(mail) && mail.mail.flags & (DRAFT | TRASH) == DRAFT) {
                            mail.hide(step, true)?;
                            self.news.changed.push(mail.mail);
                        },
                        // No such draft was found. What is still here is shown again, until the next changes say what became of it.
                        None if mail != 0 => if let Some(mut mail) = by_gmail(step, self.account, mail)?.filter(is_hidden) {
                            mail.hide(step, false)?;
                            self.news.changed.push(mail.mail);
                        },
                        _ => {}
                    }
                    Ok(news)
                })?;
                if news.is_some() || gone_there {
                    self.pass.due = now;
                }
                self.news.posts.extend(news);
                Ok(())
            }
            Job::Pass => self.passed(store, reply, now),
            Job::Profile => match reply {
                Reply::Answer(200, body) => {
                    let top: u64 = read::<Profile>(body).and_then(|profile| profile.history_id.parse().ok()).unwrap_or(0);
                    self.pass = Pass::default();
                    store.step(|step| {
                        changes::unsure(step, self.account, now)?;
                        step.execute("UPDATE accounts SET history = ?1, listing = ifnull(listing, ?4), checked = ?2 WHERE id = ?3", params![top.cast_signed(), now + MARGIN, self.account, FRONT]).map(|_| ())
                    })
                }
                _ => Ok(()),
            },
            Job::Labels => match reply {
                Reply::Answer(200, body) => {
                    let labels = read::<Labels>(body).unwrap_or_default().labels;
                    let (mut relabelled, mut changed) = (false, vec![]);
                    store.step(|step| {
                        for label in labels.iter().filter(|label| !changes::FLAGS.iter().any(|(name, _)| *name == label.id)) {
                            let number = changes::label_number(step, self.account, &label.id)?;
                            relabelled |= step.prepare_cached("UPDATE labels SET name = ?1 WHERE id = ?2 AND name != ?1")?.execute(params![label.name, number])? > 0;
                        }
                        // One that had a name and is no longer listed was deleted. One without a name came just now, maybe after this answer.
                        let mut known = step.prepare_cached("SELECT id, gmail FROM labels WHERE account = ? AND name != ''")?;
                        let known = known.query_map([self.account], |row| Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?)))?.collect::<Result<Vec<_>>>()?;
                        for (number, id) in known.into_iter().filter(|(_, id)| !labels.is_empty() && !labels.iter().any(|label| label.id == *id)) {
                            relabelled = true;
                            changed.extend(changes::forget(step, self.account, number, &id)?);
                        }
                        Ok(())
                    })?;
                    self.news.changed.extend(changed);
                    self.news.labels |= relabelled;
                    Ok(())
                }
                _ => {
                    self.labels_known = false;
                    Ok(())
                }
            },
            Job::List => self.listed(store, reply, now),
            Job::Compare => self.compared(store, reply, now),
            Job::Get(gmail, whole) => {
                self.fetching.remove(&gmail);
                let message = match reply {
                    Reply::Answer(200, body) => read::<Message>(body),
                    Reply::Answer(404, _) => return store.step(|step| gone(step, self.account, gmail, &mut self.news)),
                    reply if reply.is_lost() || reply.is_refused_for_now() => return Ok(()),
                    _ => None,
                };
                self.got(store, gmail, message, whole, now)
            }
            Job::Together(asked, whole) => {
                self.fetching.retain(|gmail| !asked.contains(gmail));
                if reply.is_refused_for_now() {
                    return Ok(());
                }
                let mut found: HashMap<u64, Message> = match reply {
                    Reply::Answer(200, body) => read::<Page>(body).unwrap_or_default().messages.into_iter().filter_map(|message| Some((crate::message::number(&message.id)?, message))).collect(),
                    _ => HashMap::new(),
                };
                for gmail in asked {
                    match found.remove(&gmail) {
                        Some(message) => self.got(store, gmail, Some(message), whole, now)?,
                        // Only an answer about this very mail tells what is the matter with it, and one that is too long to come may come in parts.
                        None => store.step(|step| alone(step, self.account, gmail))?,
                    }
                }
                Ok(())
            }
            Job::Look(mail) => {
                self.busy.remove(&mail);
                let (due, news) = (self.due(now), &mut self.news);
                store.step(|step| {
                    let Some(mut shown) = by_id(step, mail)? else { return Ok(()) };
                    match reply {
                        Reply::Answer(200, body) => {
                            let Some(message) = read::<Message>(body) else { return Ok(()) };
                            if shown.truth(step, &message.label_ids, message.history_id.parse().unwrap_or(0), due, &mut news.told)? {
                                news.changed.push(shown.mail);
                            }
                            Ok(())
                        }
                        Reply::Answer(404, _) => gone(step, self.account, shown.gmail, news),
                        _ => Ok(()),
                    }
                })
            }
            Job::Known(_) | Job::Bring(_) | Job::Name => unreachable!("answered above"),
        }
    }

    fn brought(&mut self, store: &mut Store, job: &Job, reply: &Reply, now: i64) -> Result<()> {
        if reply.is_lost() || reply.is_refused_for_now() {
            // Two seconds, four, and so on up to an hour, or up to a minute without a network.
            self.bring_after = now + (2_000 << self.bring_troubles.min(11)).min(if matches!(reply, Reply::Unsent) { 60_000 } else { 3_600_000 });
            self.bring_troubles += 1;
        } else {
            self.bring_troubles = 0;
        }
        let to = match (job, reply) {
            (Job::Name, Reply::Answer(200, body)) => {
                #[derive(Default, Deserialize)]
                struct Made {
                    #[serde(default)]
                    id: String,
                    #[serde(default)]
                    name: String,
                }
                let made: Made = read(body).unwrap_or_default();
                if !made.id.is_empty() {
                    store.step(|step| {
                        let number = changes::label_number(step, self.account, &made.id)?;
                        step.prepare_cached("UPDATE labels SET name = ? WHERE id = ?")?.execute(params![made.name, number]).map(drop)
                    })?;
                    self.news.labels = true;
                }
                return Ok(());
            }
            // It is there under a name that differs, or Gmail does not take the name. The list tells, and until it came nothing goes up.
            (Job::Name, _) => {
                self.labels_known = false;
                self.bring_after = self.bring_after.max(now + 5_000);
                return Ok(());
            }
            (Job::Known(_), Reply::Answer(200, body)) => if read::<Page>(body).is_some_and(|page| page.messages.is_empty()) { bring::NEW } else { bring::THERE },
            (Job::Bring(_), Reply::Answer(200..300, _)) => bring::CAME,
            (_, reply) if reply.is_refused_for_now() => if matches!(job, Job::Bring(_)) { bring::NEW } else { bring::ASK },
            // It may have come. Gmail's search needs a moment until it knows.
            (_, reply) if reply.is_lost() => {
                self.bring_after = self.bring_after.max(now + 60_000);
                bring::ASK
            }
            _ => bring::FAILED,
        };
        let (Job::Known(id) | Job::Bring(id)) = job else { return Ok(()) };
        self.bringing.remove(id);
        store.step(|step| bring::set(step, *id, to))
    }

    /// One page of changes, in the order in which they happened.
    fn passed(&mut self, store: &mut Store, reply: &Reply, now: i64) -> Result<()> {
        self.pass.underway = false;
        let changes = match reply {
            Reply::Answer(200, body) => read::<Changes>(body),
            // Gmail keeps them for about a week.
            Reply::Answer(404, _) => {
                self.pass = Pass::default();
                let anew = "UPDATE accounts SET history = 0, listing = iif(ifnull(listing, ?1) = ?1, ?1, ?2) WHERE id = ?3";
                return store.step(|step| step.execute(anew, params![COMPARE, COMPARE_FILES, self.account]).map(|_| ()));
            }
            _ => None,
        };
        let Some(changes) = changes else {
            // From the start again.
            self.pass.page = None;
            self.pass.due = now + 1_000;
            return Ok(());
        };
        if self.pass.page.is_none() {
            self.pass.top = changes.history_id.parse().unwrap_or(0);
        }
        self.pass.page = changes.next_page_token;
        let last = self.pass.page.is_none();
        if last {
            self.checked = now;
        }
        let (account, news, busy, pass) = (self.account, &mut self.news, &self.busy, &mut self.pass);
        let (mut seen, direct, margin) = (HashSet::new(), self.direct, if self.direct { 0 } else { MARGIN });
        let waiting = store.step(|step| {
            for record in &changes.history {
                let id = record.id.parse().unwrap_or(u64::MAX);
                for entry in &record.messages_added {
                    if let Some(gmail) = number(&entry.message.id)
                        && by_gmail(step, account, gmail)?.is_none_or(|mail| direct && id > mail.history)
                    {
                        // The newest first, before all old mail.
                        fetch(step, account, gmail, -now, 0)?;
                    }
                }
                let mut mails: Vec<Shown> = vec![];
                for (entries, on) in [(&record.labels_added, true), (&record.labels_removed, false)] {
                    for entry in entries {
                        let Some(gmail) = number(&entry.message.id) else { continue };
                        let n = match mails.iter().position(|mail| mail.gmail == gmail) {
                            Some(n) => n,
                            None => match by_gmail(step, account, gmail)? {
                                Some(mail) => {
                                    mails.push(mail);
                                    mails.len() - 1
                                }
                                None => {
                                    fetch(step, account, gmail, -now, 0)?;
                                    continue;
                                }
                            },
                        };
                        // What a look at the mail has shown already must not come again, older changes last.
                        if id > mails[n].history {
                            for label in &entry.label_ids {
                                mails[n].server(step, label, on)?;
                            }
                        }
                    }
                }
                for mail in &mut mails {
                    if id > mail.history {
                        mail.history = id;
                        mail.save(step)?;
                        seen.insert(mail.mail.id);
                    }
                }
                for gmail in record.messages_deleted.iter().filter_map(|entry| number(&entry.message.id)) {
                    gone(step, account, gmail, news)?;
                }
            }
            for mail in seen {
                news.changed.extend(by_id(step, mail)?.map(|mail| mail.mail));
            }
            if last {
                changes::settle(step, account, pass.began, busy)?;
                if pass.top > 0 {
                    pass.marks.push_back((pass.began, pass.top));
                }
                while pass.marks.get(1).is_some_and(|(began, _)| *began <= now - margin) {
                    pass.marks.pop_front();
                }
                if let Some((_, top)) = pass.marks.front().filter(|(began, _)| *began <= now - margin) {
                    step.prepare_cached("UPDATE accounts SET history = ?1 WHERE id = ?2 AND history > 0 AND history < ?1")?.execute(params![top.cast_signed(), account])?;
                }
            }
            step.prepare_cached("SELECT EXISTS (SELECT 1 FROM changes c JOIN mails m ON m.id = c.mail WHERE m.account = ? AND c.done = 0 AND c.at > 0 AND c.server IS NOT c.want)")?.query_row([account], |row| row.get::<_, bool>(0))
        })?;
        // All accounts ask at the same moments, so that one request and one wake-up serve them all.
        self.pass.due = if !last { now } else if waiting { now + 1_000.min(self.every) } else { (now / self.every + 1) * self.every };
        Ok(())
    }

    /// One page of the first listing.
    fn listed(&mut self, store: &mut Store, reply: &Reply, now: i64) -> Result<()> {
        let listing: Option<String> = store.0.prepare_cached("SELECT listing FROM accounts WHERE id = ?")?.query_row([self.account], |row| row.get(0))?;
        if let Some(listing) = listing.as_ref().filter(|listing| listing.starts_with(FILED)) {
            return self.filed(store, reply, listing != FILED, now);
        }
        // While this page was on its way, Gmail said that everything has to be compared.
        if listing.as_ref().is_some_and(|listing| listing.starts_with(COMPARE)) {
            return Ok(());
        }
        let is_front = listing.as_deref() == Some(FRONT);
        let (page, next) = match reply {
            Reply::Answer(200, body) => {
                let Some(page) = read::<Page>(body) else { return Ok(()) };
                let last = (!self.direct).then(|| FILED.into());
                (page.messages, if is_front { Some(String::new()) } else { page.next_page_token.or(last) })
            }
            // Gmail forgot where the listing was.
            Reply::Answer(400, _) => (vec![], Some(String::new())),
            _ => return Ok(()),
        };
        let first = if is_front { 1 } else { now * 1000 };
        store.step(|step| {
            for (n, (gmail, thread)) in page.iter().filter_map(|message| Some((number(&message.id)?, number(&message.thread_id).unwrap_or(0)))).enumerate() {
                if by_gmail(step, self.account, gmail)?.is_none() {
                    fetch(step, self.account, gmail, first + n as i64, thread)?;
                }
            }
            step.execute("UPDATE accounts SET listing = ? WHERE id = ?", params![next, self.account]).map(|_| ())
        })
    }

    /// One page of the old mails that have files.
    fn filed(&mut self, store: &mut Store, reply: &Reply, goes_on: bool, now: i64) -> Result<()> {
        let page = match reply {
            Reply::Answer(200, body) => read::<Page>(body),
            // Without it the names of the files show once a mail is opened.
            Reply::Answer(400..500, _) if !reply.is_refused_for_now() => Some(Page::default()),
            _ => None,
        };
        let Some(page) = page else { return Ok(()) };
        // Gmail forgot where the listing was.
        let again = goes_on && matches!(reply, Reply::Answer(400, _));
        store.step(|step| {
            for (gmail, thread) in page.messages.iter().filter_map(|message| Some((number(&message.id)?, number(&message.thread_id).unwrap_or(0)))) {
                if let Some(mail) = by_gmail(step, self.account, gmail)? {
                    // A search brought its head before this was known.
                    let bare = "SELECT files = '' AND NOT EXISTS (SELECT 1 FROM bodies WHERE mail = ?1) FROM heads WHERE mail = ?1";
                    if !step.prepare_cached(bare)?.query_row([mail.mail.id], |row| row.get::<_, bool>(0))? {
                        continue;
                    }
                    fetch(step, self.account, gmail, now * 1000, thread)?;
                }
                step.prepare_cached("UPDATE unfetched SET files = 1 WHERE account = ? AND gmail = ?")?.execute(params![self.account, gmail.cast_signed()])?;
            }
            let next = if again { Some(FILED.into()) } else { page.next_page_token.map(|page| format!("{FILED}{page}")) };
            step.execute("UPDATE accounts SET listing = ? WHERE id = ?", params![next, self.account]).map(|_| ())
        })
    }

    fn compared(&mut self, store: &mut Store, reply: &Reply, now: i64) -> Result<()> {
        let page = match reply {
            Reply::Answer(200, body) => read::<Page>(body),
            Reply::Answer(400 | 404, _) => {
                self.compare = None;
                None
            }
            _ => None,
        };
        let (Some(page), Some(compare)) = (page, &mut self.compare) else { return Ok(()) };
        for (gmail, thread) in page.messages.iter().filter_map(|message| Some((number(&message.id)?, number(&message.thread_id).unwrap_or(0)))) {
            if compare.step == 0 {
                compare.all.insert(gmail, thread);
            } else {
                compare.has.entry(gmail).or_default().push(compare.labels[compare.step - 1].clone());
            }
        }
        compare.page = page.next_page_token;
        if compare.page.is_some() {
            return Ok(());
        }
        compare.step += 1;
        if compare.step <= compare.labels.len() {
            return Ok(());
        }
        let (account, news) = (self.account, &mut self.news);
        store.step(|step| {
            let mut known = step.prepare("SELECT gmail FROM mails WHERE account = ?")?;
            let known = known.query_map([account], |row| Ok(row.get::<_, i64>(0)?.cast_unsigned()))?.collect::<Result<HashSet<_>>>()?;
            for gmail in known.iter().filter(|gmail| !outbox::is_ours(**gmail)) {
                let Some(mut mail) = by_gmail(step, account, *gmail)? else { continue };
                let open: Option<bool> = step.prepare_cached("SELECT 1 FROM changes WHERE mail = ? LIMIT 1")?.query_row([mail.mail.id], |_| Ok(true)).optional()?;
                // When it is not on the list, only an answer about this very mail counts as proof that it is gone.
                if !compare.all.contains_key(gmail) || open.is_some() || mail.history > compare.from {
                    fetch(step, account, *gmail, -now, 0)?;
                    continue;
                }
                let has = compare.has.get(gmail).map_or(&[][..], |has| has);
                let shown = mail.names(step)?;
                let differs: Vec<&String> = compare.labels.iter().filter(|label| has.contains(label) != shown.contains(label)).collect();
                if !differs.is_empty() {
                    for label in differs {
                        mail.server(step, label, has.contains(label))?;
                    }
                    mail.save(step)?;
                    news.changed.push(mail.mail);
                }
            }
            let listing: Option<String> = step.prepare_cached("SELECT listing FROM accounts WHERE id = ?")?.query_row([account], |row| row.get(0))?;
            let mut next = (!self.direct && listing.as_deref() == Some(COMPARE_FILES)).then_some(FILED);
            for (n, gmail) in compare.all.iter().rev().filter(|(gmail, _)| !known.contains(gmail)).enumerate() {
                fetch(step, account, *gmail.0, now * 1000 + n as i64, *gmail.1)?;
                next = (!self.direct).then_some(FILED);
            }
            // Gmail can show a mail that came just before all this a little later. So the first check after the start is soon.
            step.execute("UPDATE accounts SET listing = ?4, checked = iif(checked > ?1, checked, ?1 + ?2) WHERE id = ?3", params![compare.began, CHECK, account, next]).map(|_| ())
        })?;
        self.compare = None;
        Ok(())
    }

    /// The mail, or none when it cannot be read. Without `whole` it is only its head.
    fn got(&mut self, store: &mut Store, gmail: u64, message: Option<Message>, whole: bool, now: i64) -> Result<()> {
        let (account, due, news, edge, fetching) = (self.account, self.due(now), &mut self.news, &mut self.edge, &mut self.fetching);
        let new_label = store.step(|step| {
            let before: i64 = step.prepare_cached("SELECT count(*) FROM labels WHERE account = ? AND name = ''")?.query_row([account], |row| row.get(0))?;
            let mut new = None;
            if let Some(message) = &message {
                let (flags, labels) = changes::split(step, account, &message.label_ids)?;
                new = message.read(account, flags, labels);
            }
            let (Some(message), Some(mut new)) = (message, new) else {
                // Not readable. It goes to the end of the line instead of blocking it, and is tried again after the next start.
                fetching.insert(gmail);
                return step.prepare_cached("UPDATE unfetched SET rank = ? WHERE account = ? AND gmail = ?")?.execute(params![i64::MAX, account, gmail.cast_signed()]).map(|_| false);
            };
            let stays = store::stays(&new.mail, now);
            if !whole || !stays {
                new.body = None;
            }
            let place: Option<(i64, i64, bool)> = step.prepare_cached("SELECT rank, thread, files FROM unfetched WHERE account = ? AND gmail = ?")?.query_row(params![account, gmail.cast_signed()], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).optional()?;
            let (rank, thread, files) = place.unwrap_or_default();
            if !whole && !stays && rank > AHEAD {
                *edge = Some(edge.map_or(rank, |edge| edge.min(rank)));
            }
            let mut known = true;
            if store::add(step, &mut new)? {
                news.new.push(new.mail.id);
                news.changed.push(new.mail.clone());
            } else {
                if store::fill(step, new.mail.id, &new)? {
                    news.filled.push(new.mail.id);
                }
                if let Some(mut mail) = by_id(step, new.mail.id)? {
                    known = mail.truth(step, &message.label_ids, new.history, due, &mut news.told)?;
                    if known {
                        news.changed.push(mail.mail);
                    }
                }
            }
            // While its head was on its way, the list of the mails with files came and named it. Then the whole mail is still to come.
            if known && (whole || !files) {
                fetched(step, account, gmail)?;
                if stays && !whole && !step.prepare_cached("SELECT EXISTS (SELECT 1 FROM bodies WHERE mail = ?)")?.query_row([new.mail.id], |row| row.get(0))? {
                    fetch(step, account, gmail, TEXT + rank.max(0), thread.cast_unsigned())?;
                } else if !stays && !whole && new.head.preview.is_empty() {
                    fetch(step, account, gmail, LAST + rank.max(0), thread.cast_unsigned())?;
                }
            }
            let after: i64 = step.prepare_cached("SELECT count(*) FROM labels WHERE account = ? AND name = ''")?.query_row([account], |row| row.get(0))?;
            Ok(after > before)
        })?;
        if new_label {
            self.labels_known = false;
        }
        Ok(())
    }
}
