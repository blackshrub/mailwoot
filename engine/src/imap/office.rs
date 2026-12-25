//! Answers the calls of the Gmail API for a mail service that speaks IMAP and SMTP, or for Microsoft, which `graph` talks to. One thread and one connection for each account. While
//! nobody asks for anything the connection sleeps in the Inbox, and the service wakes it when mail comes.
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use base64::prelude::*;
use rustls::ClientConfig;
use serde::Deserialize;
use serde_json::{Value as Json, json};

use super::books::{self, Books, Folder, Head, Known, Labels, Place, Role, SEEN, STAR, DOOMED, Sending, What};
use super::talk::{Result, Talk, Told, Trouble, Value, coded, numbers, plain, quote, runs};
use super::wire::Woke;
use super::{Secret, Service, crlf, smtp, spoken};
use crate::mime::{self, Part, header};
use crate::query::{self, Query};
use crate::sync::{Call, Method, Reply};
use crate::{guard, index, people, when, words};

mod graph;

pub use graph::Ask;

pub type Done = Box<dyn FnOnce(Reply) + Send>;

/// A mail up to this size comes whole, and of a larger one its text comes before its files.
const WHOLE: usize = 256 << 10;
/// So much is asked for at once, so that a click waits for no more than this.
const LOAD: usize = 1 << 20;
const HEADS: &str = "(UID FLAGS INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER.FIELDS (MESSAGE-ID DATE FROM SUBJECT REFERENCES IN-REPLY-TO X-MICROSOFT-ORIGINAL-MESSAGE-ID)])";
/// So many mails are listed or moved with one command.
const PAGE: usize = 500;
/// The longest text of one part that is shown.
const LONG: usize = 2 << 20;
/// All folders are looked at so often. The Inbox tells by itself.
const ROUND: Duration = Duration::from_secs(50);
/// Some services do not say that a flag in a folder has changed. There the newest mails of each folder are looked at so often, the Inbox at each round.
const FLAGS: Duration = Duration::from_secs(5 * 60);
/// After a try to connect that came to nothing.
const PAUSE: Duration = Duration::from_secs(2);
/// A service hangs up on whoever is quiet for half an hour.
const NAP: Duration = Duration::from_secs(20 * 60);
const TRIES: u32 = 4;
/// What a list shows of a mail, for one that is not fetched whole: these headers, how it is made, and so many bytes of its text.
const ROW: &str = "FROM TO CC BCC SUBJECT DATE MESSAGE-ID CONTENT-TYPE CONTENT-TRANSFER-ENCODING LIST-ID LIST-UNSUBSCRIBE LIST-UNSUBSCRIBE-POST AUTHENTICATION-RESULTS RECEIVED";
const FIRST: usize = 2 << 10;
/// Where the service does not tell how a mail is made, so many bytes of it are fetched to see that. After so many times in a row it is not asked any more.
const BEGINNING: usize = 256 << 10;
const REFUSALS: u32 = 8;

/// For trials, in which hours go by in a moment: so many milliseconds are added to every clock in here.
pub static LATER: AtomicU64 = AtomicU64::new(0);

fn clock() -> Instant {
    Instant::now() + Duration::from_millis(LATER.load(Ordering::Relaxed))
}

/// The way to the thread of one account.
pub struct Office {
    desk: Arc<Desk>,
    clerk: Option<JoinHandle<()>>,
}

struct Desk {
    queue: Mutex<Queue>,
    bell: UnixStream,
    sleeps: AtomicBool,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<(Call, Done)>,
    secret: Option<Secret>,
    /// The person wants to know now, in all folders.
    check: bool,
    /// The network is another one, so the connection is a dead one.
    again: bool,
    closed: bool,
}

impl Desk {
    fn with<T>(&self, work: impl FnOnce(&mut Queue) -> T) -> T {
        work(&mut self.queue.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn ring(&self) {
        // When the pipe is full, the thread wakes anyway.
        let _ = (&self.bell).write(&[1]);
    }
}

impl Office {
    /// `file` holds what is known of the folders. `news` is called when there is something to ask `history` for. `ask` sends a request over HTTP.
    pub fn open(file: &Path, service: Service, secret: Secret, config: Arc<ClientConfig>, news: Box<dyn Fn() + Send>, ask: Ask) -> std::io::Result<Self> {
        let books = Books::open(file, i64::from(when::now()) * 1000 + LATER.load(Ordering::Relaxed).cast_signed()).map_err(std::io::Error::other)?;
        let (bell, ear) = UnixStream::pair()?;
        bell.set_nonblocking(true)?;
        ear.set_nonblocking(true)?;
        let desk = Arc::new(Desk { queue: Mutex::default(), bell, sleeps: AtomicBool::new(false) });
        let clerk = Clerk {
            desk: desk.clone(), ear, service, secret, config, news, books, talk: None, used: clock(), failed: None, selected: None, prefix: String::new(), others: vec![],
            stale: true, stirred: false, told: false, round: None, flagged: HashMap::new(), unlisted: None, tries: HashMap::new(), found: (String::new(), vec![]), speed: 0, refused: 0, line: graph::Line::new(ask),
        };
        let clerk = std::thread::Builder::new().name("mail service".into()).stack_size(1 << 20).spawn(move || clerk.run())?;
        Ok(Self { desk, clerk: Some(clerk) })
    }

    /// `soon` when a person waits for the answer.
    pub fn call(&self, call: Call, soon: bool, done: Done) {
        self.desk.with(|queue| if soon { queue.jobs.push_front((call, done)) } else { queue.jobs.push_back((call, done)) });
        self.desk.ring();
    }

    /// The next look goes into all folders. `again` when the connection may be a dead one.
    pub fn check(&self, again: bool) {
        self.desk.with(|queue| (queue.check, queue.again) = (true, queue.again || again));
        self.desk.ring();
    }

    /// Whether the service says by itself when mail comes, so that nobody has to ask often.
    pub fn sleeps(&self) -> bool {
        self.desk.sleeps.load(Ordering::Relaxed)
    }

    pub fn secret(&self, secret: Secret) {
        self.desk.with(|queue| queue.secret = Some(secret));
        self.desk.ring();
    }

    /// Everything that was asked before is done or forgotten when this comes back, and the files are free.
    pub fn end(mut self) {
        let clerk = self.clerk.take();
        drop(self);
        clerk.map(JoinHandle::join);
    }
}

impl Drop for Office {
    fn drop(&mut self) {
        self.desk.with(|queue| queue.closed = true);
        self.desk.ring();
    }
}

/// How a folder is now.
#[derive(Clone, Copy, Debug, Default)]
struct State {
    exists: u32,
    next: u32,
    validity: u32,
    modseq: u64,
    unseen: Option<u32>,
}

impl State {
    fn note(&mut self, name: &str, value: u64) {
        match name {
            "MESSAGES" => self.exists = value as u32,
            "UIDNEXT" => self.next = value as u32,
            "UIDVALIDITY" => self.validity = value as u32,
            "HIGHESTMODSEQ" => self.modseq = value,
            "UNSEEN" => self.unseen = Some(value as u32),
            _ => {}
        }
    }
}

/// Which copies to mark, to copy, to move and to take away so that mails get other labels.
#[derive(Default)]
struct Plan {
    count: usize,
    flags: BTreeMap<(i64, bool, &'static str), Vec<u32>>,
    copies: BTreeMap<(i64, i64), Vec<u32>>,
    moves: BTreeMap<(i64, i64), Vec<u32>>,
    drops: BTreeMap<i64, Vec<u32>>,
    /// All copies of the mails that get another place.
    touched: Vec<Place>,
    /// Sent mails that are out of the trash after this.
    restored: Vec<u64>,
}

struct Clerk {
    desk: Arc<Desk>,
    ear: UnixStream,
    service: Service,
    secret: Secret,
    config: Arc<ClientConfig>,
    news: Box<dyn Fn() + Send>,
    books: Books,
    talk: Option<Talk>,
    /// When the connection last did something.
    used: Instant,
    failed: Option<(Instant, Trouble)>,
    selected: Option<i64>,
    /// What stands before the names of all folders of the person, and before those of other people.
    prefix: String,
    others: Vec<String>,
    /// Something went wrong halfway, so the books may be behind.
    stale: bool,
    /// The Inbox said that something happened there.
    stirred: bool,
    /// The rest of the engine knows that there is news, and has not asked yet.
    told: bool,
    /// When all folders were last looked at.
    round: Option<Instant>,
    /// When the flags of each folder were last looked at.
    flagged: HashMap<i64, Instant>,
    /// The numbers in a folder that are still to be listed.
    unlisted: Option<(i64, Vec<u32>)>,
    /// How often a mail could not go out for now.
    tries: HashMap<u64, u32>,
    found: (String, Vec<u64>),
    /// So many bytes came in a second the last time.
    speed: usize,
    /// So many mails in a row whose structure the service did not tell.
    refused: u32,
    /// What is known of a service that answers over HTTP.
    line: graph::Line,
}

/// The headers of a mail, how its text begins, and its parts, by its number.
type Rows = HashMap<u32, (Vec<u8>, Vec<u8>, Option<Part>)>;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Wish {
    ids: Vec<String>,
    add_label_ids: Vec<String>,
    remove_label_ids: Vec<String>,
    label_ids: Vec<String>,
    name: String,
    id: String,
    message: Where,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Where {
    thread_id: String,
}

fn yes(body: &Json) -> Reply {
    Reply::Answer(200, body.to_string().into_bytes())
}

fn no(code: u16, why: &str) -> Reply {
    Reply::Answer(code, json!({ "error": { "message": why } }).to_string().into_bytes())
}



impl Clerk {
    fn run(mut self) {
        loop {
            let (jobs, secret, check, again) = {
                let desk = self.desk.clone();
                let Some(work) = desk.with(|queue| (!queue.closed).then(|| (std::mem::take(&mut queue.jobs), queue.secret.take(), std::mem::take(&mut queue.check), std::mem::take(&mut queue.again)))) else {
                    // Whoever still waits hears that nothing was done.
                    let jobs = desk.with(|queue| std::mem::take(&mut queue.jobs));
                    return jobs.into_iter().for_each(|(_, done)| done(Reply::Unsent));
                };
                work
            };
            if let Some(secret) = secret.filter(|secret| *secret != self.secret) {
                self.secret = secret;
                self.hang_up();
                self.failed = None;
            }
            if again {
                self.hang_up();
            }
            if check || again {
                (self.round, self.failed) = (None, None);
            }
            if jobs.is_empty() { self.rest() } else { self.work(jobs) }
        }
    }

    fn hang_up(&mut self) {
        (self.talk, self.selected, self.unlisted) = (None, None, None);
        self.stale = true;
    }

    /// What the person did comes before what comes in, and mails are fetched many at a time.
    fn work(&mut self, jobs: VecDeque<(Call, Done)>) {
        let mut wanted = vec![];
        for (call, done) in jobs {
            let mail = call.path.strip_prefix("messages/").filter(|_| call.method == Method::Get).and_then(|path| path.split_once("?format="));
            let whole = |how: &str| if how == "full" { Some(true) } else { how.starts_with("metadata").then_some(false) };
            match mail.and_then(|(id, how)| Some((u64::from_str_radix(id, 16).ok()?, whole(how)?))) {
                Some((id, whole)) => wanted.push((id, whole, call, done)),
                None => {
                    let reply = self.answer(&call);
                    done(reply);
                }
            }
        }
        // The first one says whether it is about whole mails or about rows of the list. The others wait for their turn.
        let Some(whole) = wanted.first().map(|(_, whole, ..)| *whole) else { return };
        let (now, later): (Vec<_>, Vec<_>) = wanted.into_iter().partition(|(_, one, ..)| *one == whole);
        let wanted: Vec<_> = now.into_iter().map(|(id, _, call, done)| (id, call, done)).collect();
        self.desk.with(|queue| later.into_iter().rev().for_each(|(_, _, call, done)| queue.jobs.push_front((call, done))));
        let ids: Vec<u64> = wanted.iter().map(|(id, ..)| *id).collect();
        let mut fetched = BTreeMap::new();
        let done = if whole { self.fetch(&ids, &mut fetched) } else { self.fetch_rows(&ids, &mut fetched) };
        let trouble = done.err().map(|trouble| self.trouble(trouble));
        let mut left = vec![];
        for (id, call, done) in wanted {
            match fetched.remove(&id).or_else(|| trouble.clone()) {
                Some(reply) => done(reply),
                None => left.push((call, done)),
            }
        }
        self.desk.with(|queue| left.into_iter().rev().for_each(|job| queue.jobs.push_front(job)));
    }

    fn answer(&mut self, call: &Call) -> Reply {
        self.deal(call).unwrap_or_else(|trouble| self.trouble(trouble))
    }

    fn trouble(&mut self, trouble: Trouble) -> Reply {
        match trouble {
            Trouble::Away(_) => Reply::Unsent,
            Trouble::Lost(_) => {
                self.hang_up();
                Reply::Lost
            }
            Trouble::No(why) => no(400, spoken(&why)),
            Trouble::Refused(why) => no(401, spoken(&why)),
        }
    }

    /// Sleeps until there is something to do.
    fn rest(&mut self) {
        let awake = self.doze().unwrap_or_else(|_| {
            self.hang_up();
            // Nobody says any more when mail comes. Whoever asks now makes a new connection.
            self.tell();
            false
        });
        if !awake {
            let mut one = libc::pollfd { fd: self.ear.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: the entry is ours, and its handle stays open meanwhile.
            unsafe { libc::poll(&raw mut one, 1, -1) };
        }
        self.unring();
    }

    fn unring(&mut self) {
        let mut some = [0; 64];
        while self.ear.read(&mut some).is_ok_and(|count| count == some.len()) {}
    }

    fn tell(&mut self) {
        if !self.told {
            self.told = true;
            (self.news)();
        }
    }

    /// Sleeps in the Inbox. False when that is not possible here.
    fn doze(&mut self) -> Result<bool> {
        let (Some(inbox), false) = (self.books.with_role(Role::Inbox).cloned(), self.stale) else { return Ok(false) };
        if !self.talk.as_ref().is_some_and(|talk| talk.able("IDLE")) {
            return Ok(false);
        }
        if self.selected != Some(inbox.id) {
            let state = self.select(&inbox)?;
            // Whatever came while another folder was open is not told any more once this one is.
            if inbox.next > 0 && self.differs(&inbox, &state)? {
                self.stirred = true;
                self.tell();
            }
        }
        let ear = self.ear.as_raw_fd();
        let talk = self.talk.as_mut().expect("asked above");
        talk.doze()?;
        self.desk.sleeps.store(true, Ordering::Relaxed);
        let (end, mut stirred) = (Instant::now() + NAP, false);
        loop {
            // What belongs together comes at once, or nearly.
            let time = if stirred { Duration::from_millis(20) } else { end.saturating_duration_since(Instant::now()) };
            match talk.wire().wait(ear, time)? {
                Woke::Said => stirred |= matches!(talk.overhear()?, Some(Told::Exists(_) | Told::Gone(_) | Told::Mail(..) | Told::Vanished(_))),
                Woke::Called | Woke::Late => break,
            }
        }
        talk.wire().patience(Some(Duration::from_secs(5)));
        talk.rouse(&mut |told| stirred |= matches!(told, Told::Exists(_) | Told::Gone(_) | Told::Mail(..) | Told::Vanished(_)))?;
        talk.wire().patience(None);
        self.used = clock();
        if stirred {
            self.stirred = true;
            self.tell();
        }
        Ok(true)
    }

    /// The connection, made when there is none.
    fn talk(&mut self) -> Result<&mut Talk> {
        if let Some((_, trouble)) = self.failed.as_ref().filter(|(at, _)| clock() < *at + PAUSE) {
            return Err(match trouble { Trouble::Refused(why) => Trouble::Refused(why.clone()), _ => Trouble::Away(String::new()) });
        }
        if clock() > self.used + Duration::from_secs(60) && let Some(talk) = &mut self.talk {
            // The way may have closed meanwhile. Better to know before something is asked that must not get lost.
            talk.wire().patience(Some(Duration::from_secs(5)));
            let lives = talk.run("NOOP", &mut |_| ()).is_ok();
            talk.wire().patience(None);
            if !lives {
                self.hang_up();
            }
        }
        if self.talk.is_none() {
            match self.enter() {
                Ok(talk) => (self.talk, self.failed) = (Some(talk), None),
                Err(trouble) => {
                    let trouble = match trouble { Trouble::Refused(why) => Trouble::Refused(why), Trouble::Away(why) | Trouble::Lost(why) | Trouble::No(why) => Trouble::Away(why) };
                    let same = match &trouble { Trouble::Refused(why) => Trouble::Refused(why.clone()), _ => Trouble::Away(String::new()) };
                    self.failed = Some((clock(), same));
                    return Err(trouble);
                }
            }
        }
        self.used = clock();
        Ok(self.talk.as_mut().expect("made above"))
    }

    fn enter(&mut self) -> Result<Talk> {
        let mut talk = Talk::open(&self.service.incoming, &self.service.user, &self.secret, &self.config)?;
        (self.selected, self.unlisted, self.stale) = (None, None, true);
        if talk.able("NAMESPACE") {
            let (mut prefix, mut others) = (String::new(), vec![]);
            let _ = talk.run("NAMESPACE", &mut |told| if let Told::Space(own, rest) = told { (prefix, others) = (own, rest) });
            (self.prefix, self.others) = (prefix, others.into_iter().filter(|other| !other.is_empty()).collect());
        }
        Ok(talk)
    }

    fn run_quietly(&mut self, command: &str) -> Result<String> {
        self.talk()?.run(command, &mut |_| ())
    }

    /// Everything that changes the books happens in here, and what changed for the rest of the engine goes into the journal with it.
    fn booked<T>(&mut self, quiet: bool, work: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.books.begin()?;
        let done = work(self).and_then(|done| self.books.settle(quiet).map(|_| done).map_err(Trouble::from));
        self.books.end(done.is_ok())?;
        done
    }

    // Folders.

    fn list(&mut self) -> Result<HashMap<String, State>> {
        if self.is_graph() {
            return self.graph_list().map(|()| HashMap::new());
        }
        let talk = self.talk()?;
        let (special, counts) = (talk.able("SPECIAL-USE") && talk.able("LIST-EXTENDED"), talk.able("LIST-STATUS"));
        let want = if talk.able("CONDSTORE") { "MESSAGES UIDNEXT UIDVALIDITY UNSEEN HIGHESTMODSEQ" } else { "MESSAGES UIDNEXT UIDVALIDITY UNSEEN" };
        let more = match (special, counts) {
            (true, true) => format!(" RETURN (SPECIAL-USE STATUS ({want}))"),
            (false, true) => format!(" RETURN (STATUS ({want}))"),
            (true, false) => " RETURN (SPECIAL-USE)".into(),
            (false, false) => String::new(),
        };
        let (mut listed, mut states) = (vec![], HashMap::<String, State>::new());
        let mut each = |told| match told {
            Told::Folder(like, between, name) => listed.push((like, between, name)),
            Told::Status(name, pairs) => {
                let state = states.entry(name).or_default();
                pairs.iter().for_each(|(name, value)| state.note(name, *value));
            }
            _ => {}
        };
        talk.run(&format!("LIST \"\" \"*\"{more}"), &mut each)?;
        let others = &self.others;
        // Folders of other people are not part of this mail.
        listed.retain(|(_, _, name)| !others.iter().any(|other| name.starts_with(&**other)));
        listed.dedup_by(|a, b| a.2 == b.2);
        self.books.list_folders(&listed)?;
        if !counts {
            // The service would rather not be asked this about the folder that is open.
            let open = self.selected;
            let commands: Vec<(String, String)> = self.books.folders().iter().filter(|folder| Some(folder.id) != open).map(|folder| (folder.name.clone(), format!("STATUS {} ({want})", quote(&folder.name)))).collect();
            let all: Vec<String> = commands.iter().map(|(_, command)| command.clone()).collect();
            self.talk()?.many(&all, &mut |n, told| {
                if let Told::Status(_, pairs) = told {
                    let state = states.entry(commands[n].0.clone()).or_default();
                    pairs.iter().for_each(|(name, value)| state.note(name, *value));
                }
            })?;
        }
        Ok(states)
    }

    /// Opens a folder, and gives how it is now.
    fn select(&mut self, folder: &Folder) -> Result<State> {
        self.selected = None;
        let talk = self.talk()?;
        let more = if talk.able("CONDSTORE") && !talk.able("ENABLE") { " (CONDSTORE)" } else { "" };
        let mut state = State::default();
        talk.run(&format!("SELECT {}{more}", quote(&folder.name)), &mut |told| match told {
            Told::Exists(count) => state.exists = count,
            Told::Note(note) => if let Some((name, value)) = note.split_once(' ') && name != "UNSEEN" && let Ok(value) = value.trim().parse() {
                state.note(name, value);
            },
            _ => {}
        })?;
        if state.next == 0 {
            // An old service does not say it.
            let mut last = 0;
            if state.exists > 0 {
                talk.run("UID FETCH * (UID)", &mut |told| if let Told::Mail(_, about) = told { last = last.max(uid(&about)) })?;
            }
            state.next = last + 1;
        }
        self.selected = Some(folder.id);
        Ok(state)
    }

    /// Opens a folder in order to do something with mails that the books know there.
    fn enter_folder(&mut self, id: i64) -> Result<()> {
        self.talk()?;
        if self.selected == Some(id) {
            return Ok(());
        }
        let folder = self.books.folder(id).cloned().ok_or_else(|| Trouble::No("There is no such folder any more.".into()))?;
        let state = self.select(&folder)?;
        if folder.validity != 0 && state.validity != folder.validity {
            // The numbers mean other mails now. Nothing must be done with them before the next look.
            self.stale = true;
            return Err(Trouble::Away("the folder was numbered anew".into()));
        }
        Ok(())
    }

    fn differs(&self, folder: &Folder, state: &State) -> Result<bool> {
        if folder.validity != state.validity || folder.next == 0 || state.next > folder.next || state.modseq > folder.modseq {
            return Ok(true);
        }
        let (all, unseen) = self.books.count(folder.id)?;
        Ok(folder.low <= 1 && (all != state.exists || state.modseq == 0 && state.unseen.is_some_and(|now| now != unseen)))
    }

    fn is_listed(&self) -> Result<bool> {
        Ok(self.books.fact("listed")? == 1)
    }

    /// Brings the books up to date.
    fn look(&mut self, everywhere: bool) -> Result<()> {
        if self.is_graph() {
            return self.graph_look(everywhere);
        }
        self.talk()?;
        match self.file_sent() {
            // It has to wait until the books know the new numbers.
            Err(_) if self.stale => {}
            done => done?,
        }
        let everywhere = everywhere || self.stale;
        self.booked(false, |this| {
            if !everywhere && let Some(inbox) = this.books.with_role(Role::Inbox).map(|folder| folder.id) {
                this.look_into(inbox)?;
                // It may have gone to a folder where nobody has looked yet.
                if !this.books.is_missing_one()? {
                    return Ok(());
                }
            }
            let states = this.list()?;
            let is_listed = this.is_listed()?;
            for folder in this.books.folders().to_vec() {
                if let Some(state) = states.get(&folder.name).filter(|state| state.next > 0 && folder.next == 0 && !is_listed) {
                    this.begin_at(&folder, *state)?;
                    continue;
                }
                let is_late = |state: &State| state.modseq == 0 && state.exists > 0 && (folder.role == Role::Inbox || this.flagged.get(&folder.id).is_none_or(|at| clock() > *at + FLAGS));
                let differs = match states.get(&folder.name) {
                    Some(state) => is_late(state) || this.differs(&folder, state)?,
                    // The one that is open, or one that nobody may look into.
                    None => this.selected == Some(folder.id),
                };
                if differs {
                    match this.look_into(folder.id) {
                        Err(Trouble::No(_)) => {}
                        done => done?,
                    }
                }
            }
            this.round = Some(clock());
            Ok(())
        })?;
        (self.stale, self.stirred) = (false, false);
        Ok(())
    }

    fn look_into(&mut self, id: i64) -> Result<()> {
        if self.is_graph() {
            return self.graph_look_into(id);
        }
        let Some(mut folder) = self.books.folder(id).cloned() else { return Ok(()) };
        let state = self.select(&folder)?;
        if folder.validity != state.validity {
            if folder.next > 0 {
                self.books.forget(id)?;
            }
            (folder.validity, folder.next, folder.low, folder.modseq) = (state.validity, 0, 0, 0);
            self.unlisted = None;
        }
        if folder.next == 0 {
            if !self.is_listed()? {
                return self.begin_at(&folder, state).map(drop);
            }
            let all = self.search("ALL")?;
            self.read_heads(&folder, &all)?;
            (folder.next, folder.low, folder.modseq) = (state.next.max(all.last().map_or(0, |last| last + 1)), 1, state.modseq);
            return Ok(self.books.looked(&folder)?);
        }
        let (known, unseen) = self.books.count(id)?;
        if known > 0 {
            if state.modseq > 0 {
                if state.modseq > folder.modseq {
                    self.read_flags(id, &format!("UID FETCH 1:{} (UID FLAGS) (CHANGEDSINCE {})", folder.next.max(2) - 1, folder.modseq.max(1)))?;
                }
            } else {
                // The newest ones are where things change. When the count of unread ones is another one, it was further down.
                let uids = self.books.uids(id)?;
                self.flagged.insert(id, clock());
                self.read_flags(id, &format!("UID FETCH {}:{} (UID FLAGS)", uids[uids.len().saturating_sub(300)], folder.next - 1))?;
                if uids.len() > 300 && state.unseen.is_some_and(|now| now != self.books.count(id).map_or(unseen, |(_, unseen)| unseen)) {
                    self.read_flags(id, "UID FETCH 1:* (UID FLAGS)")?;
                }
            }
        }
        let mut next = state.next;
        if state.next > folder.next {
            let heads = self.heads(&format!("{}:*", folder.next))?;
            let new: Vec<Head> = heads.into_iter().filter(|head| head.uid >= folder.next).collect();
            next = new.iter().map(|head| head.uid + 1).fold(next, u32::max);
            self.books.put(&folder, &new)?;
        }
        if folder.low <= 1 && self.books.count(id)?.0 != state.exists {
            let there: BTreeSet<u32> = self.search("ALL")?.into_iter().collect();
            let known: BTreeSet<u32> = self.books.uids(id)?.into_iter().collect();
            for uid in known.difference(&there) {
                self.books.remove(id, *uid)?;
            }
            let missing: Vec<u32> = there.difference(&known).copied().collect();
            self.read_heads(&folder, &missing)?;
            next = missing.last().map_or(next, |last| next.max(last + 1));
        }
        (folder.next, folder.modseq) = (next, state.modseq.max(folder.modseq));
        Ok(self.books.looked(&folder)?)
    }

    fn read_flags(&mut self, folder: i64, command: &str) -> Result<()> {
        let mut all = vec![];
        self.talk()?.run(command, &mut |told| if let Told::Mail(_, about) = told { all.push((uid(&about), flags(&about))) })?;
        for (uid, flags) in all {
            if let Some(flags) = flags {
                self.books.flag(folder, uid, flags)?;
            }
        }
        Ok(())
    }

    fn search(&mut self, what: &str) -> Result<Vec<u32>> {
        let talk = self.talk()?;
        let command = if talk.able("ESEARCH") { format!("UID SEARCH RETURN (ALL) {what}") } else { format!("UID SEARCH {what}") };
        let mut found = vec![];
        talk.run(&command, &mut |told| if let Told::Found(some) = told { found.extend(some.into_iter().flat_map(|(from, to)| from..=to)) })?;
        found.sort_unstable();
        found.dedup();
        Ok(found)
    }

    fn heads(&mut self, set: &str) -> Result<Vec<Head>> {
        let mut heads = vec![];
        self.talk()?.run(&format!("UID FETCH {set} {HEADS}"), &mut |told| {
            let Told::Mail(_, about) = told else { return };
            let (mut head, flags) = (Head { uid: uid(&about), ..Head::default() }, flags(&about));
            for (name, value) in &about {
                match &**name {
                    "RFC822.SIZE" => head.size = value.number().unwrap_or(0) as usize,
                    "INTERNALDATE" => head.came = books::date(&value.text()).unwrap_or(0),
                    name if name.starts_with("BODY[HEADER") => if let Value::Text(raw) = value { head.headers = mime::headers(raw).0 },
                    _ => {}
                }
            }
            // Without its headers it is only news about flags.
            if head.uid > 0 && let Some(flags) = flags && about.iter().any(|(name, _)| name.starts_with("BODY[")) {
                head.flags = flags;
                heads.push(head);
            }
        })?;
        Ok(heads)
    }

    fn read_heads(&mut self, folder: &Folder, uids: &[u32]) -> Result<()> {
        for some in uids.rchunks(PAGE) {
            let mut heads = self.heads(&numbers(some.iter().copied()))?;
            heads.sort_by_key(|head| std::cmp::Reverse(head.uid));
            self.books.put(folder, &heads)?;
        }
        Ok(())
    }

    /// Lists some more mails for the first time, the newest of each folder first. False when all are listed.
    fn list_more(&mut self) -> Result<bool> {
        if self.is_graph() {
            return self.graph_list_more();
        }
        let order = |role: Role| match role { Role::Inbox => 0, Role::Trash | Role::Spam => 2, _ => 1 };
        let Some(mut folder) = self.books.folders().iter().filter(|folder| folder.low != 1).min_by_key(|folder| (order(folder.role), folder.role != Role::Sent, folder.id)).cloned() else { return Ok(false) };
        folder = self.begin(&folder)?;
        if folder.low > 1 {
            self.enter_folder(folder.id).or_else(|trouble| if folder.validity == 0 { Ok(()) } else { Err(trouble) })?;
            let mut left = match self.unlisted.take().filter(|(id, _)| *id == folder.id) {
                Some((_, left)) => left,
                None => self.search(&format!("UID 1:{}", folder.low - 1))?.into_iter().filter(|uid| *uid < folder.low).collect(),
            };
            let some = left.split_off(left.len().saturating_sub(PAGE));
            self.read_heads(&folder, &some)?;
            folder.low = if left.is_empty() { 1 } else { some[0] };
            self.unlisted = Some((folder.id, left));
        }
        self.books.looked(&folder)?;
        Ok(true)
    }

    /// Opens a folder for the first time. Whatever is put there from now on is seen as new, and the rest is listed later.
    fn begin(&mut self, folder: &Folder) -> Result<Folder> {
        if folder.next > 0 {
            return Ok(folder.clone());
        }
        if self.is_listed()? {
            // Nobody lists the rest of it any more, so all of it is read now.
            self.look_into(folder.id)?;
            return Ok(self.books.folder(folder.id).cloned().unwrap_or_else(|| folder.clone()));
        }
        let state = match self.select(folder) {
            Ok(state) => state,
            Err(Trouble::No(_)) => State::default(),
            Err(trouble) => return Err(trouble),
        };
        self.begin_at(folder, state)
    }

    fn begin_at(&mut self, folder: &Folder, state: State) -> Result<Folder> {
        let low = if state.exists == 0 { 1 } else { state.next };
        let folder = Folder { validity: state.validity, next: state.next.max(1), low, modseq: state.modseq, ..folder.clone() };
        self.unlisted = None;
        self.books.looked(&folder)?;
        Ok(folder)
    }

    // The calls.

    fn deal(&mut self, call: &Call) -> Result<Reply> {
        let (path, query) = call.path.split_once('?').unwrap_or((&call.path, ""));
        let asked: HashMap<&str, String> = query.split('&').filter_map(|pair| pair.split_once('=')).map(|(name, value)| (name, unescaped(value))).collect();
        let number = |name: &str| asked.get(name).and_then(|text| text.parse::<i64>().ok());
        let wish: Wish = call.body.as_ref().and_then(|body| serde_json::from_str(body).ok()).unwrap_or_default();
        let hex = |text: &str| u64::from_str_radix(text, 16).unwrap_or(0);
        self.line.hint = Some(hex(&wish.message.thread_id)).filter(|thread| *thread != 0);
        let parts: Vec<&str> = path.split('/').collect();
        Ok(match (call.method, &parts[..]) {
            (Method::Get, ["profile"]) => {
                if self.is_graph() {
                    self.fresh()?;
                } else {
                    self.talk()?;
                }
                if self.books.folders().is_empty() {
                    self.booked(false, |this| this.list().map(drop))?;
                }
                yes(&json!({ "emailAddress": self.service.user, "historyId": self.books.top()?.to_string() }))
            }
            (Method::Get, ["history"]) => self.history(number("startHistoryId").unwrap_or(0), number("pageToken"))?,
            (Method::Get, ["labels"]) => {
                self.fresh()?;
                let system = ["INBOX", "SENT", "DRAFT", "TRASH", "SPAM", "UNREAD", "STARRED"].map(|id| json!({ "id": id, "name": id }));
                let own = self.books.folders().iter().filter(|folder| folder.role == Role::Own).map(|folder| json!({ "id": folder.label(), "name": self.shown(folder) }));
                yes(&json!({ "labels": system.into_iter().chain(own).collect::<Vec<_>>() }))
            }
            (Method::Post, ["labels"]) => self.make_label(&wish.name)?,
            (Method::Patch, ["labels", id]) => self.name_label(id, &wish.name)?,
            (Method::Delete, ["labels", id]) => self.drop_label(id)?,
            (Method::Get, ["messages"]) if let Some(text) = asked.get("q") => match text.strip_prefix("rfc822msgid:") {
                Some(marker) => {
                    self.fresh()?;
                    let there = self.books.marked(books::mark(marker))?;
                    yes(&json!({ "messages": there.iter().map(short).collect::<Vec<_>>() }))
                }
                None => self.find(text, number("maxResults").unwrap_or(100) as usize, number("pageToken").unwrap_or(0) as usize)?,
            },
            (Method::Get, ["messages"]) => self.page(asked.get("labelIds").map(|label| &**label), number("pageToken").unwrap_or(0), number("maxResults").unwrap_or(500) as usize)?,
            (Method::Post, ["messages"]) => self.bring(call.raw.as_deref().unwrap_or_default(), &wish.label_ids)?,
            (Method::Post, ["messages", "batchModify"]) => {
                let ids: Vec<u64> = wish.ids.iter().map(|id| hex(id)).collect();
                self.change(&ids, &wish.add_label_ids, &wish.remove_label_ids)?;
                Reply::Answer(204, vec![])
            }
            (Method::Post, ["messages", id, "modify"]) => {
                if self.change(&[hex(id)], &wish.add_label_ids, &wish.remove_label_ids)? == 0 { no(404, "Not found") } else { yes(&json!({ "id": id })) }
            }
            (Method::Get, ["messages", id]) => {
                self.fresh()?;
                let Some(known) = self.books.mail(hex(id))? else { return Ok(no(404, "Not found")) };
                let Some(labels) = self.books.labels(known.n)? else { return Ok(no(404, "Not found")) };
                if asked.get("format").is_some_and(|format| format == "raw") {
                    let Some(raw) = self.whole(&known)? else { return Ok(no(404, "Not found")) };
                    yes(&json!({ "id": id, "raw": BASE64_URL_SAFE_NO_PAD.encode(raw) }))
                } else {
                    yes(&self.about(&known, &labels)?)
                }
            }
            (Method::Get, ["messages", id, "attachments", at]) => self.attachment(hex(id), at)?,
            // Nothing is saved by that here. The mails are asked for one by one.
            (Method::Get, ["threads", _]) if asked.get("format").is_some_and(|format| format != "minimal") => no(404, "Not found"),
            (Method::Get, ["threads", id]) => {
                self.fresh()?;
                let mut mails = vec![];
                for known in match asked.get("of") { Some(marker) => self.books.marked(books::mark(marker))?, None => self.books.thread(hex(id))? } {
                    if let Some(mut labels) = self.books.labels(known.n)? {
                        // Wherever somebody has put it since, it went out.
                        if self.books.sending(self.books.mark_of(known.n)?)? == Sending::Done && !labels.contains("DRAFT") {
                            labels.insert("SENT".into());
                        }
                        mails.push(self.about(&known, &labels)?);
                    }
                }
                if mails.is_empty() { no(404, "Not found") } else { yes(&json!({ "id": id, "messages": mails })) }
            }
            (Method::Get, ["drafts"]) => {
                self.fresh()?;
                let mark = books::mark(asked.get("q").map_or("", |text| text.strip_prefix("rfc822msgid:").unwrap_or(text)));
                let there = self.drafts(mark)?;
                yes(&json!({ "drafts": there.first().map(|known| json!({ "id": format!("r{mark:x}"), "message": short(known) })) .into_iter().collect::<Vec<_>>() }))
            }
            (Method::Post, ["drafts", "send"]) => self.send(hex(wish.id.trim_start_matches('r')), call.raw.as_deref())?,
            (Method::Post, ["drafts"]) => self.keep(call.raw.as_deref().unwrap_or_default(), None)?,
            (Method::Put, ["drafts", id]) => self.keep(call.raw.as_deref().unwrap_or_default(), Some(hex(id.trim_start_matches('r'))))?,
            (Method::Get, ["drafts", id]) => self.draft(hex(id.trim_start_matches('r')))?,
            (Method::Delete, ["drafts", id]) => {
                self.fresh()?;
                self.drop_drafts(hex(id.trim_start_matches('r')), 0)?;
                Reply::Answer(204, vec![])
            }
            _ => no(404, "Not found"),
        })
    }

    /// Looks again when something went wrong, before anything is told from the books.
    fn fresh(&mut self) -> Result<()> {
        if self.stale { self.look(true) } else { Ok(()) }
    }

    fn history(&mut self, start: i64, page: Option<i64>) -> Result<Reply> {
        if page.is_none() {
            self.told = false;
            let round = self.round.is_none_or(|at| clock() > at + ROUND);
            // Microsoft does not say by itself when mail comes.
            if round || self.stirred || self.stale || self.is_graph() {
                self.look(round)?;
            }
        }
        let after = page.unwrap_or(start);
        let Some(records) = self.books.since(after, PAGE)? else { return Ok(no(404, "Not found")) };
        let next = (records.len() == PAGE).then(|| records.last().map(|record| record.n.to_string())).flatten();
        let mut all = vec![];
        for record in records {
            let mail = json!({ "id": format!("{:x}", record.id) });
            let mut one = json!({ "id": record.n.to_string(), "messages": [mail] });
            match record.what {
                What::Came => one["messagesAdded"] = json!([{ "message": mail }]),
                What::Gone => one["messagesDeleted"] = json!([{ "message": mail }]),
                What::Labels(added, removed) => {
                    if !added.is_empty() {
                        one["labelsAdded"] = json!([{ "message": mail, "labelIds": added }]);
                    }
                    if !removed.is_empty() {
                        one["labelsRemoved"] = json!([{ "message": mail, "labelIds": removed }]);
                    }
                }
            }
            all.push(one);
        }
        Ok(yes(&json!({ "history": all, "historyId": self.books.top()?.to_string(), "nextPageToken": next })))
    }

    fn page(&mut self, label: Option<&str>, after: i64, most: usize) -> Result<Reply> {
        self.fresh()?;
        loop {
            let rows = self.books.listed(label, after, most)?;
            let full = rows.len() >= most;
            if full || self.is_listed()? {
                let next = rows.last().filter(|_| full).map(|(n, _)| n.to_string());
                return Ok(yes(&json!({ "messages": rows.iter().map(|(_, id)| json!({ "id": format!("{id:x}") })).collect::<Vec<_>>(), "nextPageToken": next })));
            }
            if !self.booked(true, Self::list_more)? {
                self.books.finish()?;
            }
        }
    }

    fn about(&self, known: &Known, labels: &Labels) -> Result<Json> {
        Ok(json!({ "id": format!("{:x}", known.id), "threadId": format!("{:x}", known.thread), "labelIds": labels, "historyId": self.books.top()?.to_string(), "internalDate": known.date.max(0).to_string() }))
    }

    // Reading.

    /// Where a mail is read best: in the folder that is open already.
    fn where_is(&self, known: &Known) -> Result<Option<Place>> {
        let places = self.books.places(known.n)?;
        Ok(places.iter().find(|place| Some(place.folder) == self.selected).or(places.first()).copied())
    }

    /// Fetches some of these mails, as many as go in one load. The ones that are in no answer are still to be fetched.
    fn fetch(&mut self, ids: &[u64], fetched: &mut BTreeMap<u64, Reply>) -> Result<()> {
        if self.is_graph() {
            return self.graph_fetch(ids, fetched);
        }
        self.fresh()?;
        let (mut from, mut load, mut some): (Option<i64>, usize, Vec<(u32, Known)>) = (None, 0, vec![]);
        // Over a slow line less comes at once, because a click has to wait for what is on its way.
        let most = if self.speed == 0 { LOAD / 4 } else { (self.speed / 3).clamp(64 << 10, LOAD) };
        for id in ids {
            let place = match self.books.mail(*id)? {
                Some(known) => self.where_is(&known)?.map(|place| (known, place)),
                None => None,
            };
            let Some((known, place)) = place else {
                fetched.insert(*id, no(404, "Not found"));
                continue;
            };
            if from.is_some_and(|from| from != place.folder) || load > 0 && load + place.size > most {
                continue;
            }
            from = Some(place.folder);
            if place.size > WHOLE {
                if some.is_empty() {
                    self.enter_folder(place.folder)?;
                    if let Some(payload) = self.in_parts(place.uid)? {
                        let reply = self.told_whole(&known, &payload.gmail("s"), payload.header("Message-ID").is_empty())?;
                        fetched.insert(*id, reply);
                        return Ok(());
                    }
                } else {
                    continue;
                }
            }
            load += place.size.max(1);
            some.push((place.uid, known));
        }
        let Some(folder) = from.filter(|_| !some.is_empty()) else { return Ok(()) };
        self.enter_folder(folder)?;
        some.sort_by_key(|(uid, _)| *uid);
        let mut came: Vec<(u32, Vec<u8>)> = vec![];
        let start = Instant::now();
        self.talk()?.run(&format!("UID FETCH {} (UID BODY.PEEK[])", numbers(some.iter().map(|(uid, _)| *uid))), &mut |told| {
            if let Told::Mail(_, about) = told {
                let at = uid(&about);
                came.extend(about.into_iter().find_map(|(name, value)| if let ("BODY[]", Value::Text(raw)) = (&*name, value) { Some((at, raw)) } else { None }));
            }
        })?;
        let bytes: usize = came.iter().map(|(_, raw)| raw.len()).sum();
        if bytes > 32 << 10 {
            self.speed = bytes * 1000 / (start.elapsed().as_millis() as usize).max(1);
        }
        for (uid, raw) in came {
            if let Some((_, known)) = some.iter().find(|(one, _)| *one == uid) {
                let mut part = mime::read(&raw);
                self.vouch(&mut part.headers);
                fetched.insert(known.id, self.told_whole(known, &part.gmail("w"), part.header("Message-ID").trim().is_empty())?);
            }
        }
        if some.iter().any(|(_, known)| !fetched.contains_key(&known.id)) {
            // It is no longer there, and the next look tells where it is.
            self.look(true)?;
            self.still(folder, some.iter().filter(|(_, known)| !fetched.contains_key(&known.id)).map(|(uid, _)| *uid).collect())?;
            for (uid, known) in some.iter().filter(|(_, known)| !fetched.contains_key(&known.id)).cloned().collect::<Vec<_>>() {
                if self.books.at(folder, uid)?.is_some_and(|now| now.id == known.id) {
                    // It is there, and the service does not give it. Better to say so than to ask for it for ever.
                    fetched.insert(known.id, self.told_whole(&known, &unreadable(), true)?);
                }
            }
        }
        Ok(())
    }

    /// What a list shows of these mails: who wrote, about what, the first words, and which files there are. Many of them come in one answer.
    fn fetch_rows(&mut self, ids: &[u64], fetched: &mut BTreeMap<u64, Reply>) -> Result<()> {
        if self.is_graph() {
            return self.graph_rows(ids, fetched);
        }
        self.fresh()?;
        let (mut from, mut some): (Option<i64>, BTreeMap<u32, Known>) = (None, BTreeMap::new());
        for id in ids {
            let place = match self.books.mail(*id)? {
                Some(known) => self.where_is(&known)?.map(|place| (known, place)),
                None => None,
            };
            match place {
                Some((known, place)) if from.is_none_or(|from| from == place.folder) => {
                    from = Some(place.folder);
                    some.insert(place.uid, known);
                }
                Some(_) => {}
                None => _ = fetched.insert(*id, no(404, "Not found")),
            }
        }
        let Some(folder) = from else { return Ok(()) };
        self.enter_folder(folder)?;
        let mut rows = Rows::new();
        self.read_rows(&some.keys().copied().collect::<Vec<_>>(), &mut rows)?;
        for (uid, known) in &some {
            let Some((head, text, tree)) = rows.remove(uid).filter(|(head, ..)| !head.is_empty()) else { continue };
            let begins = mime::read(&[head.trim_ascii_end(), b"\r\n\r\n", &text[..]].concat());
            let mut row = match tree {
                Some(mut tree) => {
                    tree.each(&mut |part| if part.parts.is_empty() { part.body = begins.find(&part.at).filter(|_| part.is_text()).and_then(|same| same.body.clone()) });
                    tree
                }
                None => Part { headers: vec![], ..begins.clone() },
            };
            row.headers.clone_from(&begins.headers);
            self.vouch(&mut row.headers);
            let nameless = row.header("Message-ID").trim().is_empty();
            fetched.insert(known.id, self.told_whole(known, &row.gmail("s"), nameless)?);
        }
        if some.values().any(|known| !fetched.contains_key(&known.id)) {
            self.look(true)?;
            self.still(folder, some.iter().filter(|(_, known)| !fetched.contains_key(&known.id)).map(|(uid, _)| *uid).collect())?;
            for (uid, known) in &some {
                if !fetched.contains_key(&known.id) && self.books.at(folder, *uid)?.is_some_and(|now| now.id == known.id) {
                    fetched.insert(known.id, self.told_whole(known, &unreadable(), true)?);
                }
            }
        }
        Ok(())
    }

    /// Asks whether these are still in the folder. They may have gone while they were fetched.
    fn still(&mut self, folder: i64, uids: Vec<u32>) -> Result<()> {
        let places = uids.into_iter().map(|uid| self.books.at(folder, uid)?.map(|known| self.books.places(known.n)).transpose()).collect::<rusqlite::Result<Vec<_>>>()?;
        let places: Vec<Place> = places.into_iter().flatten().flatten().filter(|place| place.folder == folder).collect();
        self.booked(false, |this| this.verify(&places).map(drop))
    }

    fn read_rows(&mut self, uids: &[u32], rows: &mut Rows) -> Result<()> {
        let set = numbers(uids.iter().copied());
        if self.refused < REFUSALS {
            let answer = self.talk()?.run(&format!("UID FETCH {set} (UID BODYSTRUCTURE BODY.PEEK[HEADER.FIELDS ({ROW})] BODY.PEEK[TEXT]<0.{FIRST}>)"), &mut |told| {
                let Told::Mail(_, about) = told else { return };
                let row = rows.entry(uid(&about)).or_default();
                for (name, value) in about {
                    match (&*name, value) {
                        ("BODYSTRUCTURE", value) => row.2 = structure(&value, "", 0),
                        (name, Value::Text(raw)) if name.starts_with("BODY[HEADER") => row.0 = raw,
                        (name, Value::Text(raw)) if name.starts_with("BODY[TEXT") => row.1 = raw,
                        _ => {}
                    }
                }
            });
            match answer {
                Err(Trouble::No(_)) => {}
                answer => {
                    self.refused = 0;
                    return answer.map(drop);
                }
            }
            // Some services stumble over the structure of a broken mail, and then say nothing about the others either.
            if uids.len() > 1 {
                let (some, others) = uids.split_at(uids.len() / 2);
                self.read_rows(some, rows)?;
                return self.read_rows(others, rows);
            }
            self.refused += 1;
        }
        // Then the beginning of the mail itself tells of its files.
        self.talk()?.run(&format!("UID FETCH {set} (UID BODY.PEEK[]<0.{BEGINNING}>)"), &mut |told| {
            let Told::Mail(_, about) = told else { return };
            let number = uid(&about);
            for (name, value) in about {
                if name.starts_with("BODY[]") && let Value::Text(raw) = value {
                    let (_, at) = mime::headers(&raw);
                    rows.insert(number, (raw[..at].to_vec(), raw[at..].to_vec(), Some(mime::read(&raw))));
                }
            }
        }).map(drop)
    }

    /// Whether a sender is who they say is checked by the service, which writes the result into the mail. Anybody can write such a line too, so
    /// only the one of the service itself counts. Without one it says that nobody checked.
    fn vouch(&self, headers: &mut Vec<(String, String)>) {
        let is_result = |name: &str| name.eq_ignore_ascii_case("Authentication-Results");
        let host = |text: &str| guard::owned(text.trim().trim_end_matches('.')).to_ascii_lowercase();
        let by = header(headers, "Received").split_whitespace().skip_while(|word| !word.eq_ignore_ascii_case("by")).nth(1).map(host).unwrap_or_default();
        let own = host(&self.service.incoming.name);
        // Microsoft does not sign its line, and always writes one, above everything that came with the mail.
        let is_microsoft = self.is_graph() || ["office365.com", "outlook.com"].contains(&&*own);
        let is_ours = |value: &str| is_microsoft || {
            let who = host(value.split([';', ' ']).next().unwrap_or_default());
            !who.is_empty() && (who == own || who == by)
        };
        let found = headers.iter().position(|(name, value)| is_result(name) && is_ours(value)).map(|n| headers.remove(n).1);
        headers.retain(|(name, _)| !is_result(name));
        headers.push(("Authentication-Results".into(), found.unwrap_or_else(|| format!("{own}; none"))));
    }

    fn told_whole(&self, known: &Known, payload: &Json, nameless: bool) -> Result<Reply> {
        let Some(labels) = self.books.labels(known.n)? else { return Ok(no(404, "Not found")) };
        let mut mail = self.about(known, &labels)?;
        mail["payload"] = payload.clone();
        if nameless && let Some(headers) = mail["payload"]["headers"].as_array_mut() {
            // A draft from a program that gives none is found again by this one.
            headers.push(json!({ "name": "Message-ID", "value": format!("<{}>", books::nameless(known.id)) }));
        }
        Ok(yes(&mail))
    }

    /// The headers and the text of a large mail, while its files stay at the service.
    fn in_parts(&mut self, uid: u32) -> Result<Option<Part>> {
        let (mut head, mut tree) = (vec![], None);
        let answer = self.talk()?.run(&format!("UID FETCH {uid} (UID BODY.PEEK[HEADER] BODYSTRUCTURE)"), &mut |told| {
            let Told::Mail(_, about) = told else { return };
            for (name, value) in about {
                match (&*name, value) {
                    ("BODY[HEADER]", Value::Text(raw)) => head = raw,
                    ("BODYSTRUCTURE", value) => tree = structure(&value, "", 0),
                    _ => {}
                }
            }
        });
        match answer {
            // Some services stumble over the structure of a broken mail.
            Err(Trouble::No(_)) => return Ok(None),
            answer => answer?,
        };
        let Some(mut tree) = tree.filter(|_| !head.is_empty()) else { return Ok(None) };
        let mut texts = vec![];
        tree.each(&mut |part| if part.parts.is_empty() && (part.is_text() || part.size <= 4096) { texts.push(part.at.clone()) });
        if !texts.is_empty() {
            let want: Vec<String> = texts.iter().map(|at| format!("BODY.PEEK[{at}]<0.{LONG}>")).collect();
            let mut bodies = HashMap::new();
            self.talk()?.run(&format!("UID FETCH {uid} ({})", want.join(" ")), &mut |told| {
                if let Told::Mail(_, about) = told {
                    bodies.extend(about.into_iter().filter_map(|(name, value)| if let Value::Text(raw) = value { Some((name.strip_prefix("BODY[")?.split(']').next()?.to_string(), raw)) } else { None }));
                }
            })?;
            tree.each(&mut |part| if let Some(raw) = bodies.remove(&part.at) {
                let body = mime::unpack(&raw, part.header("Content-Transfer-Encoding"));
                (part.size, part.body) = (body.len(), Some(body));
            });
        }
        // The headers of a mail with one part are also those of that part, and more exact than what the structure says.
        tree.headers = mime::headers(&head).0;
        self.vouch(&mut tree.headers);
        Ok(Some(tree))
    }

    /// The mail as it lies at the service.
    fn whole(&mut self, known: &Known) -> Result<Option<Vec<u8>>> {
        if self.is_graph() {
            return self.graph_whole(known);
        }
        let Some(place) = self.where_is(known)? else { return Ok(None) };
        self.enter_folder(place.folder)?;
        self.section(place.uid, "")
    }

    fn section(&mut self, uid: u32, at: &str) -> Result<Option<Vec<u8>>> {
        let mut found = None;
        self.talk()?.run(&format!("UID FETCH {uid} (UID BODY.PEEK[{at}])"), &mut |told| {
            if let Told::Mail(_, about) = told {
                let name = format!("BODY[{at}]");
                found = about.into_iter().find_map(|(one, value)| if let (true, Value::Text(raw)) = (one.eq_ignore_ascii_case(&name), value) { Some(raw) } else { None }).or(found.take());
            }
        })?;
        Ok(found)
    }

    fn attachment(&mut self, id: u64, at: &str) -> Result<Reply> {
        self.fresh()?;
        let gone = || Ok(no(404, "Not found"));
        let Some(known) = self.books.mail(id)? else { return gone() };
        let bytes = if let Some(at) = at.strip_prefix('w') {
            self.whole(&known)?.and_then(|raw| mime::read(&raw).find(at).and_then(|part| part.body.clone()))
        } else if self.is_graph() {
            self.graph_file(&known, at.strip_prefix('g').unwrap_or(at))?
        } else {
            let at = at.trim_start_matches('s');
            let Some(place) = self.where_is(&known)?.filter(|_| at.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.')) else { return gone() };
            self.enter_folder(place.folder)?;
            // The only part of a mail has no headers of its own.
            let own = if at == "1" { None } else { self.section(place.uid, &format!("{at}.MIME"))?.filter(|raw| raw.len() > 4) };
            let headers = match own { Some(own) => own, None => self.section(place.uid, "HEADER")?.unwrap_or_default() };
            let how = header(&mime::headers(&headers).0, "Content-Transfer-Encoding").to_string();
            self.section(place.uid, at)?.map(|raw| mime::unpack(&raw, &how))
        };
        match bytes {
            Some(bytes) => Ok(yes(&json!({ "size": bytes.len(), "data": BASE64_URL_SAFE_NO_PAD.encode(bytes) }))),
            None => gone(),
        }
    }

    // Changing.

    /// The folder with this role, made when there is none.
    fn ensure(&mut self, role: Role) -> Result<Folder> {
        if let Some(folder) = self.books.with_role(role) {
            return Ok(folder.clone());
        }
        let name = match role { Role::Sent => "Sent", Role::Drafts => "Drafts", Role::Trash => "Trash", Role::Spam => "Junk", _ => "Archive" };
        if self.is_graph() {
            self.graph_make(name)?;
            self.graph_list()?;
            return self.books.with_role(role).cloned().ok_or_else(|| Trouble::No(format!("Outlook made no folder {name}.")));
        }
        let name = format!("{}{name}", self.prefix);
        self.run_quietly(&format!("CREATE {}", quote(&name)))?;
        let _ = self.run_quietly(&format!("SUBSCRIBE {}", quote(&name)));
        self.list()?;
        self.books.with_role(role).cloned().ok_or_else(|| Trouble::No(format!("The mail service made no folder {name}.")))
    }

    /// Changes labels and flags of mails. Gives how many of them there are.
    fn change(&mut self, ids: &[u64], add: &[String], remove: &[String]) -> Result<usize> {
        self.fresh()?;
        for id in ids {
            if self.books.mail(*id)?.map(|known| self.books.labels(known.n)).transpose()?.flatten().is_none() {
                // Somebody else may have moved it a moment ago.
                self.look(true)?;
                break;
            }
        }
        // Where a mail came from has to be on the disk before the service hears of anything, because its answer may never come.
        let plan = self.booked(false, |this| {
            let mut plan = this.plan(ids, add, remove)?;
            for _ in 0..3 {
                // Microsoft moves this very copy or none, so only what is thrown away has to be looked at before.
                if plan.touched.is_empty() || this.is_graph() && plan.drops.is_empty() || this.verify(&plan.touched)? {
                    break;
                }
                plan = this.plan(ids, add, remove)?;
            }
            Ok(plan)
        })?;
        self.booked(false, |this| this.carry_out(plan))
    }

    /// What to do for these labels, as far as the books know.
    fn plan(&mut self, ids: &[u64], add: &[String], remove: &[String]) -> Result<Plan> {
        let mut plan = Plan::default();
        let Plan { count, flags, copies, moves, drops, touched, restored } = &mut plan;
        for id in ids {
            let Some(known) = self.books.mail(*id)? else { continue };
            let Some(has) = self.books.labels(known.n)? else { continue };
            *count += 1;
            let places: Vec<Place> = self.books.places(known.n)?.into_iter().filter(|place| place.flags & DOOMED == 0).collect();
            for (label, on) in add.iter().map(|label| (label, true)).chain(remove.iter().map(|label| (label, false))) {
                let (flag, want) = match &**label { "UNREAD" => ("\\Seen", !on), "STARRED" => ("\\Flagged", on), _ => continue };
                // Also where it is so already, as far as anybody here knows. An answer may have been lost.
                for place in &places {
                    flags.entry((place.folder, want, flag)).or_default().push(place.uid);
                }
            }
            let is_place = |label: &&String| !matches!(&***label, "UNREAD" | "STARRED");
            let mut want: BTreeSet<String> = has.iter().filter(is_place).cloned().collect();
            let before = want.clone();
            want.extend(add.iter().filter(is_place).cloned());
            want.retain(|label| !remove.contains(label));
            let sent = self.books.with_role(Role::Sent).map(|folder| folder.id).filter(|_| add.iter().chain(remove).any(|label| is_place(&label)));
            // What was sent comes out of the trash as a sent mail, also when the answer to that was lost halfway.
            let restores = match sent {
                Some(sent) if !want.contains("TRASH") && !want.contains("SPAM") && self.books.origin(*id)? == Some(sent) => Some(sent),
                _ => None,
            };
            restored.extend(restores.map(|_| *id));
            let restores = restores.filter(|sent| !places.iter().any(|place| place.folder == *sent));
            // Nothing may be left to do because an answer was lost. Then the books are wrong about where it is, and `verify` finds that out.
            if add.iter().chain(remove).any(|label| is_place(&label)) {
                touched.extend(places.iter().copied());
            }
            if want == before && restores.is_none() {
                continue;
            }
            let away = ["TRASH", "SPAM"].into_iter().find(|label| add.iter().any(|one| one == label));
            let mut to: Vec<i64> = vec![];
            if let Some(away) = away {
                to.push(self.ensure(if away == "TRASH" { Role::Trash } else { Role::Spam })?.id);
                if let Some(sent) = sent.filter(|sent| !before.contains("TRASH") && !before.contains("SPAM") && places.iter().any(|place| place.folder == *sent)) {
                    self.books.set_origin(*id, sent)?;
                }
            } else {
                for label in &want {
                    match self.books.of_label(label) {
                        Some(folder) => to.push(folder.id),
                        None if label == "INBOX" || label.starts_with("Label_") => return Err(Trouble::No("There is no such label any more.".into())),
                        None => {}
                    }
                }
                // It goes there first. The way out of the trash is the last step, so whoever sees that done knows that all of it is.
                if let Some(sent) = restores.filter(|sent| !to.contains(sent)) {
                    to.insert(0, sent);
                }
                // Whoever undoes names the labels it had, and mail without any lies in the archive.
                if to.is_empty() {
                    to.push(self.ensure(Role::Archive)?.id);
                }
            }
            let missing: Vec<i64> = to.iter().copied().filter(|to| !places.iter().any(|place| place.folder == *to)).collect();
            // A copy in the trash of a mail that is also elsewhere stays what it is, and so does one in the archive.
            let has_kept = |place: &&Place| to.contains(&place.folder);
            let mut surplus: VecDeque<Place> = places.iter().filter(|place| !has_kept(place)).copied().collect();
            let Some(source) = places.iter().find(has_kept).or(places.first()).copied() else { continue };
            let last = missing.len().saturating_sub(1);
            for (n, to) in missing.into_iter().enumerate() {
                // Copies come before moves, so the one that is moved is still there for them.
                match if n == last { surplus.pop_front() } else { None } {
                    Some(place) => moves.entry((place.folder, to)).or_default().push(place.uid),
                    None => copies.entry((surplus.front().map_or(source, |place| *place).folder, to)).or_default().push(surplus.front().map_or(source, |place| *place).uid),
                }
            }
            // What only the copy says that goes away would go with it: a star, or that nobody has read the mail.
            for (label, bit, flag, on) in [("STARRED", STAR, "\\Flagged", true), ("UNREAD", SEEN, "\\Seen", false)] {
                if !surplus.is_empty() && has.contains(label) && !add.iter().chain(remove).any(|one| one == label) {
                    for place in places.iter().filter(|place| (place.flags & bit != 0) != on && !surplus.iter().any(|one| (one.folder, one.uid) == (place.folder, place.uid))) {
                        flags.entry((place.folder, on, flag)).or_default().push(place.uid);
                    }
                }
            }
            for place in surplus {
                drops.entry(place.folder).or_default().push(place.uid);
            }
        }
        Ok(plan)
    }

    /// Whether these copies are there and as the books say. A mail is never taken out of one folder because of a copy that another program has
    /// thrown away, or that we have marked ourselves before the answer was lost.
    fn verify(&mut self, places: &[Place]) -> Result<bool> {
        if self.is_graph() {
            return self.graph_verify(places);
        }
        let mut all: BTreeMap<i64, BTreeMap<u32, u8>> = BTreeMap::new();
        for place in places {
            all.entry(place.folder).or_default().insert(place.uid, place.flags);
        }
        let mut same = true;
        for (folder, uids) in all {
            self.enter_folder(folder)?;
            for some in uids.keys().copied().collect::<Vec<_>>().chunks(PAGE) {
                let mut now = HashMap::new();
                self.talk()?.run(&format!("UID FETCH {} (UID FLAGS)", numbers(some.iter().copied())), &mut |told| if let Told::Mail(_, about) = told { now.insert(uid(&about), flags(&about)); })?;
                for uid in some {
                    match now.get(uid) {
                        Some(Some(flags)) if *flags == uids[uid] => {}
                        Some(Some(flags)) => {
                            self.books.flag(folder, *uid, *flags)?;
                            same = false;
                        }
                        Some(None) => {}
                        None => {
                            self.books.remove(folder, *uid)?;
                            same = false;
                        }
                    }
                }
            }
        }
        Ok(same)
    }

    fn carry_out(&mut self, plan: Plan) -> Result<usize> {
        let Plan { count, flags, copies, moves, drops, restored, .. } = plan;
        for ((folder, on, flag), mut uids) in flags {
            uids.sort_unstable();
            if self.is_graph() {
                self.graph_mark(folder, on, flag, &uids)?;
                continue;
            }
            self.enter_folder(folder)?;
            for some in uids.chunks(PAGE) {
                self.run_quietly(&format!("UID STORE {} {}FLAGS.SILENT ({flag})", numbers(some.iter().copied()), if on { '+' } else { '-' }))?;
                let bit = if flag == "\\Seen" { SEEN } else { STAR };
                for uid in some {
                    let now = self.books.at(folder, *uid)?.map(|known| self.books.places(known.n)).transpose()?.and_then(|places| places.into_iter().find(|place| (place.folder, place.uid) == (folder, *uid)));
                    if let Some(place) = now {
                        self.books.flag(folder, *uid, if on { place.flags | bit } else { place.flags & !bit })?;
                    }
                }
            }
        }
        let mut unsure = BTreeSet::new();
        for (all, is_move) in [(copies, false), (moves, true)] {
            for ((from, to), mut uids) in all {
                uids.sort_unstable();
                for some in uids.chunks(PAGE) {
                    self.transfer(from, to, some, is_move, &mut unsure)?;
                }
            }
        }
        for (folder, mut uids) in drops {
            uids.sort_unstable();
            if self.is_graph() {
                self.graph_expunge(folder, &uids)?;
                continue;
            }
            self.enter_folder(folder)?;
            for some in uids.chunks(PAGE) {
                self.expunge(folder, some)?;
            }
        }
        for folder in unsure {
            self.look_into(folder)?;
        }
        for id in restored {
            self.books.no_origin(id)?;
        }
        Ok(count)
    }

    /// Takes mails out of the folder that is open. Without the way to name them, they are only marked: the one that takes away everything
    /// that is marked would also take what another program has marked.
    fn expunge(&mut self, folder: i64, uids: &[u32]) -> Result<()> {
        let set = numbers(uids.iter().copied());
        self.run_quietly(&format!("UID STORE {set} +FLAGS.SILENT (\\Deleted)"))?;
        if self.talk()?.able("UIDPLUS") {
            self.run_quietly(&format!("UID EXPUNGE {set}"))?;
            uids.iter().try_for_each(|uid| self.books.remove(folder, *uid))?;
        } else {
            uids.iter().try_for_each(|uid| self.books.flag(folder, *uid, SEEN | DOOMED))?;
        }
        Ok(())
    }

    fn transfer(&mut self, from: i64, to: i64, uids: &[u32], is_move: bool, unsure: &mut BTreeSet<i64>) -> Result<()> {
        if self.is_graph() {
            return self.graph_transfer(from, to, uids, is_move);
        }
        let target = self.books.folder(to).cloned().ok_or_else(|| Trouble::No("There is no such folder any more.".into()))?;
        self.begin(&target)?;
        self.enter_folder(from)?;
        let mut mails = vec![];
        for uid in uids {
            if let Some(known) = self.books.at(from, *uid)? {
                let place = self.books.places(known.n)?.into_iter().find(|place| (place.folder, place.uid) == (from, *uid));
                mails.push((known, place.unwrap_or(Place { folder: from, uid: *uid, flags: SEEN, size: 0 })));
            }
        }
        let (set, mut note) = (numbers(uids.iter().copied()), String::new());
        let at_once = is_move && self.talk()?.able("MOVE");
        let words = self.talk()?.run(&format!("UID {} {set} {}", if at_once { "MOVE" } else { "COPY" }, quote(&target.name)), &mut |told| if let Told::Note(text) = told && text.starts_with("COPYUID ") { note = text })?;
        let words = if note.is_empty() { words.trim_start_matches('[').split(']').next().unwrap_or_default().to_string() } else { note };
        let mut pairs = vec![];
        if let ["COPYUID", _, old, new] = words.split(' ').collect::<Vec<_>>()[..] {
            let flat = |text: &str| runs(text).into_iter().flat_map(|(from, to)| from..=to).take(PAGE * 2).collect::<Vec<u32>>();
            pairs = flat(old).into_iter().zip(flat(new)).collect();
        }
        if is_move && !at_once {
            self.expunge(from, uids)?;
        }
        for (known, place) in mails {
            match pairs.iter().find(|(old, _)| *old == place.uid) {
                Some((_, new)) => self.books.place(known.n, Place { folder: to, uid: *new, flags: place.flags & !DOOMED, ..place })?,
                None => {
                    unsure.insert(to);
                }
            }
            if at_once {
                self.books.remove(from, place.uid)?;
            }
        }
        Ok(())
    }

    // Labels.

    fn shown(&self, folder: &Folder) -> String {
        let name = folder.name.strip_prefix(&*self.prefix).filter(|name| !name.is_empty()).unwrap_or(&folder.name);
        let name = plain(name);
        if folder.between.is_empty() || folder.between == "/" { name } else { name.replace(&folder.between, "/") }
    }

    fn written(&self, name: &str) -> String {
        let between = self.books.folders().first().map_or("/", |folder| &*folder.between).to_string();
        let clean = |part: &str| if between.is_empty() || between == "/" { part.trim().to_string() } else { part.trim().replace(&between, "-") };
        let parts: Vec<String> = name.split('/').map(clean).filter(|part| !part.is_empty()).collect();
        format!("{}{}", self.prefix, coded(&parts.join(if between.is_empty() { "/" } else { &between })))
    }

    fn make_label(&mut self, name: &str) -> Result<Reply> {
        self.fresh()?;
        let taken = self.books.folders().iter().any(|folder| self.shown(folder).eq_ignore_ascii_case(name));
        let written = self.written(name);
        if taken || written == self.prefix {
            return Ok(no(409, "Label name exists or conflicts"));
        }
        if self.is_graph() {
            self.graph_make(&written)?;
        } else {
            self.run_quietly(&format!("CREATE {}", quote(&written)))?;
            let _ = self.run_quietly(&format!("SUBSCRIBE {}", quote(&written)));
        }
        self.booked(false, |this| this.list().map(drop))?;
        match self.books.folders().iter().find(|folder| folder.name == written) {
            Some(folder) => Ok(yes(&json!({ "id": folder.label(), "name": self.shown(folder) }))),
            None => Ok(no(400, "The mail service did not make this folder.")),
        }
    }

    fn name_label(&mut self, id: &str, name: &str) -> Result<Reply> {
        self.fresh()?;
        let Some(folder) = self.books.of_label(id).filter(|folder| folder.role == Role::Own).cloned() else { return Ok(no(404, "Not found")) };
        let written = self.written(name);
        if self.books.folders().iter().any(|other| other.id != folder.id && self.shown(other).eq_ignore_ascii_case(name)) || written == self.prefix {
            return Ok(no(409, "Label name exists or conflicts"));
        }
        if written != folder.name {
            if self.selected == Some(folder.id) {
                self.selected = None;
            }
            if self.is_graph() {
                self.graph_rename(&folder, &written)?;
            } else {
                self.run_quietly(&format!("RENAME {} {}", quote(&folder.name), quote(&written)))?;
                let _ = self.run_quietly(&format!("SUBSCRIBE {}", quote(&written)));
            }
            self.booked(false, |this| {
                this.books.rename(folder.id, &written)?;
                this.list().map(drop)
            })?;
        }
        Ok(yes(&json!({ "id": id, "name": name })))
    }

    /// The mails of a label stay, as they do at Gmail. A folder that is not empty is never thrown away.
    fn drop_label(&mut self, id: &str) -> Result<Reply> {
        self.fresh()?;
        let Some(folder) = self.books.of_label(id).filter(|folder| folder.role == Role::Own).cloned() else { return Ok(no(404, "Not found")) };
        loop {
            self.booked(false, |this| this.look_into(folder.id))?;
            let mails: Vec<u64> = self.books.listed(Some(id), 0, PAGE)?.into_iter().map(|(_, mail)| mail).collect();
            if mails.is_empty() {
                break;
            }
            self.change(&mails, &[], &[id.to_string()])?;
        }
        if self.is_graph() {
            return Ok(if self.graph_drop(&folder)? { Reply::Answer(204, vec![]) } else { no(400, "The folder is not empty.") });
        }
        let state = self.select(&folder)?;
        let kept = self.books.uids(folder.id)?.len() as u32;
        if state.exists > kept {
            return Ok(no(400, "The folder is not empty."));
        }
        if let Some(inbox) = self.books.with_role(Role::Inbox).cloned() {
            self.select(&inbox)?;
        }
        self.run_quietly(&format!("DELETE {}", quote(&folder.name)))?;
        let _ = self.run_quietly(&format!("UNSUBSCRIBE {}", quote(&folder.name)));
        self.booked(false, |this| this.list().map(drop))?;
        Ok(Reply::Answer(204, vec![]))
    }

    // Putting mails there.

    /// Puts a mail into a folder and gives what the books know of it then.
    fn append(&mut self, folder: &Folder, flags: &str, raw: &[u8], date: Option<i64>) -> Result<Known> {
        if self.is_graph() {
            return self.graph_append(folder, raw);
        }
        let folder = &self.begin(folder)?;
        let date = date.map(written_date).unwrap_or_default();
        let words = self.talk()?.append(&folder.name, flags, &date, &crlf(raw))?;
        let new = words.trim_start_matches('[').split(']').next().unwrap_or_default().split(' ').collect::<Vec<_>>();
        let uid = if let ["APPENDUID", _, uid] = new[..] { uid.parse().ok() } else { None };
        let headers = mime::headers(raw).0;
        self.booked(false, |this| {
            if let Some(uid) = uid {
                let mut bits = if flags.contains("\\Seen") { SEEN } else { 0 };
                bits |= if flags.contains("\\Flagged") { STAR } else { 0 };
                let came = books::date(&date).unwrap_or_else(|| i64::from(when::now()) * 1000);
                this.books.put(folder, &[Head { uid, flags: bits, size: raw.len(), came, headers: headers.clone(), ..Head::default() }])?;
                if let Some(known) = this.books.at(folder.id, uid)? {
                    return Ok(known);
                }
            }
            this.look_into(folder.id)?;
            let mark = books::marker(&headers).map(books::mark);
            let mut there = vec![];
            for known in mark.map(|mark| this.books.marked(mark)).transpose()?.unwrap_or_default() {
                there.extend(this.books.places(known.n)?.iter().any(|place| place.folder == folder.id).then_some(known));
            }
            there.into_iter().next().ok_or_else(|| Trouble::Lost("the mail that was put there is not to be seen".into()))
        })
    }

    /// A mail from another program.
    fn bring(&mut self, raw: &[u8], labels: &[String]) -> Result<Reply> {
        if self.is_graph() {
            // Outlook takes a mail from elsewhere only as a draft, which it is not.
            return Ok(no(400, "Outlook does not take mail from another program."));
        }
        self.fresh()?;
        let mut to: Vec<Folder> = labels.iter().filter_map(|label| self.books.of_label(label).filter(|folder| !folder.label().is_empty()).cloned()).collect();
        if to.is_empty() {
            to.push(self.ensure(Role::Archive)?);
        }
        let has = |label: &str| labels.iter().any(|one| one == label);
        let flags = [(!has("UNREAD"), "\\Seen"), (has("STARRED"), "\\Flagged")].iter().filter(|(on, _)| *on).map(|(_, flag)| *flag).collect::<Vec<_>>().join(" ");
        let date = books::date(header(&mime::headers(raw).0, "Date"));
        let known = self.append(&to[0], &flags, raw, date)?;
        if to.len() > 1 {
            let more: Vec<String> = to[1..].iter().map(Folder::label).collect();
            self.change(&[known.id], &more, &[])?;
        }
        Ok(yes(&short(&known)))
    }

    /// The drafts with this marker, the newest first.
    fn drafts(&self, mark: u64) -> Result<Vec<Known>> {
        let Some(folder) = self.books.with_role(Role::Drafts).map(|folder| folder.id) else { return Ok(vec![]) };
        let mut found = vec![];
        for known in self.books.marked(mark)? {
            if self.books.places(known.n)?.iter().any(|place| place.folder == folder && place.flags & DOOMED == 0) {
                found.push(known);
            }
        }
        Ok(found)
    }

    /// Takes the drafts with this marker away, except for one.
    fn drop_drafts(&mut self, mark: u64, except: u64) -> Result<()> {
        let Some(folder) = self.books.with_role(Role::Drafts).map(|folder| folder.id) else { return Ok(()) };
        let mut uids = vec![];
        for known in self.drafts(mark)?.iter().filter(|known| known.id != except) {
            uids.extend(self.books.places(known.n)?.iter().filter(|place| place.folder == folder).map(|place| place.uid));
        }
        if uids.is_empty() {
            return Ok(());
        }
        uids.sort_unstable();
        if self.is_graph() {
            return self.graph_drop_drafts(folder, &uids);
        }
        self.enter_folder(folder)?;
        self.booked(false, |this| this.expunge(folder, &uids))
    }

    /// Keeps a draft. The marker names it, so doing it again after a lost answer leaves one.
    fn keep(&mut self, raw: &[u8], old: Option<u64>) -> Result<Reply> {
        self.fresh()?;
        let headers = mime::headers(raw).0;
        let Some(mark) = books::marker(&headers).map(books::mark) else { return Ok(no(400, "A draft needs a Message-ID.")) };
        if old.is_some() && self.drafts(old.unwrap_or(mark))?.is_empty() {
            return Ok(no(404, "Not found"));
        }
        let folder = self.ensure(Role::Drafts)?;
        let known = self.append(&folder, "\\Draft \\Seen", raw, None)?;
        self.drop_drafts(mark, known.id)?;
        if let Some(old) = old.filter(|old| *old != mark) {
            self.drop_drafts(old, known.id)?;
        }
        Ok(yes(&json!({ "id": format!("r{mark:x}"), "message": short(&known) })))
    }

    /// Whether a draft is still one. After a send that had no answer this decides what became of the mail.
    fn draft(&mut self, mark: u64) -> Result<Reply> {
        self.look(true)?;
        if self.books.sending(mark)? == Sending::Maybe {
            // Among the sent mails, where the search for a proof comes next, or nobody knows. It is never sent once more by itself.
            // A mail that goes out over Graph leaves the drafts by itself, and an own look has just told which ones there are.
            if self.is_sent(mark)? || self.is_graph() && self.drafts(mark)?.is_empty() {
                self.drop_drafts(mark, 0)?;
                self.books.set_sending(mark, Sending::Done, &[])?;
            } else {
                self.books.set_sending(mark, Sending::Nobody, &[])?;
            }
            return Ok(no(404, "Not found"));
        }
        Ok(match self.drafts(mark)?.first() {
            Some(known) => yes(&json!({ "id": format!("r{mark:x}"), "message": short(known) })),
            None => no(404, "Not found"),
        })
    }

    /// Whether a mail lies where only mail that went out can be. Another program may have sorted it already.
    fn is_sent(&self, mark: u64) -> Result<bool> {
        for known in self.books.marked(mark)? {
            if self.books.labels(known.n)?.is_some_and(|labels| !labels.contains("DRAFT") && !labels.contains("TRASH")) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn send(&mut self, mark: u64, raw: Option<&[u8]>) -> Result<Reply> {
        self.fresh()?;
        if self.is_graph() && self.books.sending(mark)? != Sending::Maybe && let Some(draft) = self.drafts(mark)?.first().copied() {
            return self.graph_send(mark, draft, raw);
        }
        let raw = match (raw, self.drafts(mark)?.first().copied()) {
            (_, None) => return Ok(no(404, "Not found")),
            (Some(raw), _) => raw.to_vec(),
            (None, Some(known)) => match self.whole(&known)? {
                Some(raw) => raw,
                None => return Ok(no(404, "Not found")),
            },
        };
        if self.books.sending(mark)? == Sending::Maybe {
            // Only the search for a proof may decide about this one.
            return Ok(Reply::Lost);
        }
        let headers = mime::headers(&raw).0;
        let of = |name: &str| people::addresses(header(&headers, name)).into_iter().map(|(_, address)| address);
        let from = of("From").next().unwrap_or_else(|| self.service.user.clone());
        let mut to: Vec<String> = of("To").chain(of("Cc")).chain(of("Bcc")).collect();
        to.sort_unstable();
        to.dedup();
        if to.is_empty() {
            return Ok(no(400, "The mail has no recipient."));
        }
        let (books, letter) = (&self.books, smtp::Letter { from: &from, to: &to, mail: &raw });
        let sent = smtp::send(&self.service.outgoing, self.service.sender(), &self.secret, &self.config, &letter, &mut || Ok(books.set_sending(mark, Sending::Maybe, &raw)?));
        match sent {
            Ok(()) => {
                self.tries.remove(&mark);
                self.books.set_sending(mark, Sending::Gone, &raw)?;
            }
            Err(Trouble::Lost(_)) => return Ok(Reply::Lost),
            Err(trouble) => {
                self.books.set_sending(mark, Sending::Not, &[])?;
                return match trouble {
                    // Not now, for whatever reason. After some tries the person has to know.
                    Trouble::Away(why) => {
                        let tries = self.tries.entry(mark).or_default();
                        *tries += 1;
                        if *tries < TRIES || !why.starts_with(|first: char| first.is_ascii_digit()) {
                            return Err(Trouble::Away(why));
                        }
                        self.tries.remove(&mark);
                        Err(Trouble::No(why))
                    }
                    trouble => Err(trouble),
                };
            }
        }
        // It is on its way, so whatever goes wrong from here on is no reason to say otherwise.
        if let Err(Trouble::Lost(_)) = self.file_sent() {
            self.hang_up();
        }
        let sent = self.books.marked(mark)?.into_iter().find(|known| self.books.labels(known.n).is_ok_and(|labels| labels.is_some_and(|labels| labels.contains("SENT"))));
        let id = sent.map_or_else(|| books::identity(&headers, ""), |known| known.id);
        Ok(yes(&json!({ "id": format!("{id:x}"), "threadId": sent.map(|known| format!("{:x}", known.thread)) })))
    }

    /// Puts the copies of mails that went out among the sent ones.
    fn file_sent(&mut self) -> Result<()> {
        while let Some((mark, raw)) = self.books.unfiled()? {
            if !self.service.keeps {
                let folder = self.ensure(Role::Sent)?;
                // An earlier try may have come through, or the service does it by itself.
                self.booked(false, |this| this.look_into(folder.id))?;
                if !self.is_sent(mark)? {
                    self.append(&folder, "\\Seen", &raw, None)?;
                }
            }
            self.drop_drafts(mark, 0)?;
            self.books.set_sending(mark, Sending::Done, &[])?;
        }
        Ok(())
    }

    // Searching.

    /// Looks for mails at the service, which also knows the text of those that are not here yet.
    fn find(&mut self, text: &str, most: usize, from: usize) -> Result<Reply> {
        self.fresh()?;
        if from == 0 || self.found.0 != text {
            self.found = (text.into(), self.search_all(text)?);
        }
        let all = &self.found.1;
        let some: Vec<Json> = all.iter().skip(from).take(most).map(|id| json!({ "id": format!("{id:x}") })).collect();
        let next = (from + some.len() < all.len()).then(|| (from + some.len()).to_string());
        Ok(yes(&json!({ "messages": some, "nextPageToken": next })))
    }

    /// Whether somebody who searches in a place of this name means this folder.
    fn is_called(&self, folder: &Folder, name: &str) -> bool {
        let label = match &*name.to_lowercase() { "sent" => "SENT", "drafts" | "draft" => "DRAFT", "trash" => "TRASH", "spam" | "junk" => "SPAM", "inbox" => "INBOX", _ => "" };
        if label.is_empty() { self.shown(folder).eq_ignore_ascii_case(name) } else { folder.label() == label }
    }

    fn search_all(&mut self, text: &str) -> Result<Vec<u64>> {
        let now = when::now();
        let context = query::Context { now, offset: &when::offset, account: None, place: &|_| None };
        let Some(query) = query::parse(text, &context) else { return Ok(vec![]) };
        if self.is_graph() {
            return self.graph_search(&query);
        }
        let mut place = None;
        let Some(keys) = keys(&query, &mut place) else { return Ok(vec![]) };
        let wanted = |folder: &&Folder| match &place {
            Some(name) => self.is_called(folder, name),
            None => !matches!(folder.role, Role::Trash | Role::Spam),
        };
        let folders: Vec<Folder> = self.books.folders().iter().filter(wanted).cloned().collect();
        let mut found: Vec<Known> = vec![];
        for folder in folders {
            match self.enter_folder(folder.id) {
                Err(Trouble::No(_)) => continue,
                done => done?,
            }
            let mut hits = vec![];
            let command = format!("UID SEARCH {}{}", if keys.1.is_empty() { "" } else { "CHARSET UTF-8 " }, keys.0);
            let pieces: Vec<&[u8]> = keys.1.iter().map(|piece| piece.as_bytes()).collect();
            match self.talk()?.long(&command, &pieces, &mut |told| if let Told::Found(some) = told { hits.extend(some.into_iter().flat_map(|(from, to)| from..=to)) }) {
                Err(Trouble::No(_)) => continue,
                done => done?,
            };
            hits.sort_unstable();
            let hits = &hits[hits.len().saturating_sub(300)..];
            let mut unknown = vec![];
            for uid in hits {
                match self.books.at(folder.id, *uid)? {
                    Some(known) => found.push(known),
                    None => unknown.push(*uid),
                }
            }
            if !unknown.is_empty() && folder.next > 0 {
                // From a part of the folder that the first listing has not reached.
                self.booked(true, |this| this.read_heads(&folder, &unknown))?;
                for uid in unknown {
                    found.extend(self.books.at(folder.id, uid)?);
                }
            }
        }
        found.sort_by_key(|known| (std::cmp::Reverse(known.date), known.id));
        found.dedup_by_key(|known| known.id);
        Ok(found.into_iter().map(|known| known.id).collect())
    }
}

fn unreadable() -> Json {
    mime::read(b"Subject: (This mail cannot be read)\r\nContent-Type: text/plain\r\n\r\nThe mail service lists this mail but does not give its text.").gmail("w")
}

fn short(known: &Known) -> Json {
    json!({ "id": format!("{:x}", known.id), "threadId": format!("{:x}", known.thread) })
}

fn uid(about: &[(String, Value)]) -> u32 {
    about.iter().find(|(name, _)| name == "UID").and_then(|(_, value)| value.number()).unwrap_or(0) as u32
}

fn flags(about: &[(String, Value)]) -> Option<u8> {
    let (_, all) = about.iter().find(|(name, _)| name == "FLAGS")?;
    Some(all.list().iter().fold(0, |flags, one| flags | match &*one.text().to_lowercase() { "\\seen" => SEEN, "\\flagged" => STAR, "\\deleted" => DOOMED, _ => 0 }))
}

fn unescaped(text: &str) -> String {
    let (mut bytes, mut rest) = (vec![], text.as_bytes());
    while let Some((first, after)) = rest.split_first() {
        rest = after;
        bytes.push(match first {
            b'+' => b' ',
            b'%' if let Some(code) = after.get(..2).and_then(|two| u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok()) => {
                rest = &after[2..];
                code
            }
            first => *first,
        });
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A time as IMAP writes it: `01-Jul-2003 08:52:37 +0000`.
fn written_date(ms: i64) -> String {
    let (day, month, year, rest) = day(ms.div_euclid(1000));
    format!("{day:02}-{month}-{year} {:02}:{:02}:{:02} +0000", rest / 3600, rest / 60 % 60, rest % 60)
}

fn day(seconds: i64) -> (i64, &'static str, i64, i64) {
    let (days, rest) = (seconds.div_euclid(86_400) + 719_468, seconds.rem_euclid(86_400));
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let names = ["Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec", "Jan", "Feb"];
    (of_year - (153 * month + 2) / 5 + 1, names[month as usize], year + era * 400 + i64::from(month >= 10), rest)
}

/// A search as IMAP writes it. Words with other letters than those of English come as pieces of their own, for which the service asks.
/// `None` when it cannot be said there.
fn keys(query: &Query, place: &mut Option<String>) -> Option<(String, Vec<String>)> {
    let mut text = String::new();
    if !write_keys(query, place, &mut text) {
        return None;
    }
    let mut pieces = text.split('\0');
    let first = pieces.next()?.trim().to_string();
    Some((if first.is_empty() { "ALL".into() } else { first }, pieces.map(String::from).collect()))
}

fn write_keys(query: &Query, place: &mut Option<String>, text: &mut String) -> bool {
    let date = |time: u32| {
        let (day, month, year, _) = day(i64::from(time) + i64::from(when::offset(time)));
        format!("{day}-{month}-{year}")
    };
    let key = match query {
        Query::All(all) => return all.iter().all(|one| write_keys(one, place, text)),
        Query::Any(all) => {
            for (n, one) in all.iter().enumerate() {
                if n + 1 < all.len() {
                    text.push_str("OR ");
                }
                text.push('(');
                // A place inside of a choice cannot be said.
                if !write_keys(one, &mut None, text) {
                    return false;
                }
                text.truncate(text.trim_end().len());
                text.push_str(") ");
            }
            return true;
        }
        Query::Word { word, parts, .. } | Query::Phrase { typed: word, parts, .. } => {
            let name = match *parts { words::FROM => "FROM", words::TO => "TO", words::SUBJECT => "SUBJECT", _ => "TEXT" };
            if !word.is_ascii() {
                text.push_str(&format!("{name} {{{}}}\r\n\0{word} ", word.len()));
                return true;
            }
            format!("{name} {}", quote(word))
        }
        Query::Flag { flag: index::UNREAD, set } => if *set { "UNSEEN" } else { "SEEN" }.into(),
        Query::Flag { flag: index::FLAGGED, set } => if *set { "FLAGGED" } else { "UNFLAGGED" }.into(),
        // Whether a mail has files is known here, once the mail is.
        Query::Flag { .. } => return true,
        Query::In(name) => {
            *place = Some(name.clone());
            return true;
        }
        Query::Since(time) => format!("SINCE {}", date(*time)),
        Query::Before(time) => format!("BEFORE {}", date(*time)),
    };
    text.push_str(&key);
    text.push(' ');
    true
}

/// Reads what the service says about how a mail is made.
fn structure(value: &Value, at: &str, deep: usize) -> Option<Part> {
    let all = value.list();
    if deep > 20 || all.is_empty() {
        return None;
    }
    let inside = |n: usize| if at.is_empty() { n.to_string() } else { format!("{at}.{n}") };
    let pairs = |value: Option<&Value>| value.map(|list| list.list().as_chunks::<2>().0.iter().map(|two| (two[0].text().to_lowercase(), two[1].text())).collect::<Vec<_>>()).unwrap_or_default();
    let line = |first: String, pairs: Vec<(String, String)>| pairs.into_iter().fold(first, |line, (name, value)| {
        if name.ends_with('*') { format!("{line}; {name}={value}") } else { format!("{line}; {name}=\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\"")) }
    });
    if let Value::List(_) = all[0] {
        let count = all.iter().take_while(|one| matches!(one, Value::List(_))).count();
        let parts: Vec<Part> = all[..count].iter().enumerate().filter_map(|(n, one)| structure(one, &inside(n + 1), deep + 1)).collect();
        let kind = format!("multipart/{}", all.get(count).map(Value::text).unwrap_or_default().to_lowercase());
        return (!parts.is_empty()).then(|| Part { headers: vec![("Content-Type".into(), line(kind.clone(), pairs(all.get(count + 1))))], kind, at: at.into(), body: None, size: 0, parts });
    }
    let text = |n: usize| all.get(n).map(Value::text).unwrap_or_default();
    let kind = format!("{}/{}", text(0), text(1)).to_lowercase();
    let size = all.get(6).and_then(Value::number).unwrap_or(0) as usize;
    let more = if kind.starts_with("text/") { 9 } else if kind == "message/rfc822" && matches!(all.get(8), Some(Value::List(_))) { 11 } else { 8 };
    let mut headers = vec![("Content-Type".into(), line(kind.clone(), pairs(all.get(2)))), ("Content-Transfer-Encoding".into(), text(5))];
    if !text(3).is_empty() {
        headers.push(("Content-ID".into(), text(3)));
    }
    if let Some([Value::Text(how), pairs_, ..]) = all.get(more).map(Value::list) {
        headers.push(("Content-Disposition".into(), line(String::from_utf8_lossy(how).into_owned(), pairs(Some(pairs_)))));
    }
    // Four letters for three bytes, and a line end after 76 of them.
    let size = if text(5).eq_ignore_ascii_case("base64") { size / 78 * 57 + size % 78 * 3 / 4 } else { size };
    Some(Part { kind, headers, at: if at.is_empty() { "1".into() } else { at.into() }, body: None, size, parts: vec![] })
}

impl From<rusqlite::Error> for Trouble {
    fn from(trouble: rusqlite::Error) -> Self {
        Self::Lost(trouble.to_string())
    }
}
