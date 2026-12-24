//! Runs all accounts on one thread that sleeps until something is due. The questions "what changed?" of all accounts go out in one request,
//! so 21 accounts cost the network and the battery as much as one.
use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::fmt::Write;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::changes::{Action, Undo};
use crate::google::{Code, Google, Token, form};
use crate::invite::Said;
use crate::index::{DRAFT, GONE, INBOX, LIST, Mail, SENT, SPAM, TRASH, UNREAD};
use crate::message::{Message, attached, number};
use crate::outbox::{Post, Written};
use crate::people::addresses;
use crate::rule::Rule;
use crate::bring::{Brought, Found};
use crate::store::{Account, Store};
use crate::sync::{Call, Method, News, Reply, Sync};
use crate::when;
use crate::words::Words;
use crate::{Haste, haste};

pub struct Request {
    pub method: Method,
    pub url: String,
    /// Who asks. Empty when the body says so.
    pub token: String,
    pub kind: &'static str,
    pub body: Option<Vec<u8>>,
}

pub type Done = Box<dyn FnOnce(Reply) + Send>;

/// The key of each address, which Google gave when the person signed in.
pub type Keys = BTreeMap<String, String>;

pub enum Event {
    Answer(u16, u64, Reply),
    /// To several calls in one request.
    Answers(Vec<(u16, u64)>, Reply),
    Token(u16, Reply),
    /// The three steps of signing in.
    Code(Google, Code),
    Exchanged(Reply),
    Known(Token, Reply),
    /// Where Google has the photo of this address.
    Face(String, Reply),
    /// The person looks at the window, or no longer does.
    Front(bool),
    /// The person wants to know now whether there is new mail.
    Check,
    Online(bool),
    /// The person does something with these mails.
    Act(Vec<u32>, Action),
    /// Takes the last of these back.
    Undo,
    /// Is called when everything that was told before is done.
    Reached(Box<dyn FnOnce() + Send>),
    /// The mail as the person has written it so far. It leaves at this time, in milliseconds since 1970, or stays a draft without one.
    Write(Paper, Option<i64>),
    /// The mail with this marker shall not leave yet, and is a draft again.
    Hold(u16, String),
    /// The person threw it away.
    Away(u16, String),
    /// The whole mail as Gmail has it, with its headers and files.
    Whole(u32, GiveMail),
    Parts(u16, u64, Reply),
    /// A file of this mail, by the name under which Gmail keeps it.
    Bytes(u32, String, GiveBytes),
    /// The mail as it went over the net.
    Raw(u32, GiveBytes),
    /// The person looks at an invitation whose calendar is not here yet.
    Invite(u32),
    Invited(u32, Reply),
    /// What the person says to an invitation, for the next time they look at it. The answer itself is a mail like others.
    Said(u32, Said),
    /// A label of this account: a new one with a name, another name for the one that Gmail calls so, or none any more.
    Label(u16, Option<String>, Option<String>),
    Labelled(u16, Reply),
    /// Mail from these, an address or `@` and a domain, goes to Trash if it is newer than the time beside it.
    Blocked(Vec<(String, u32)>),
    /// Whose mail comes in as read, as far as it came through a list. It lies in the Inbox like any other and adds nothing to what is unread.
    /// Older mail that is still on its way to this Mac is treated the same.
    Quiet(Vec<String>),
    /// What happens with some of the mail that comes in, as the person wants it.
    Rules(Vec<Rule>),
    /// The same with mails that are here already.
    Rule(Vec<u32>, Rule),
    /// Mails of other programs shall come into this account, or no more of them.
    Bring(u16, Vec<Found>),
    StopBringing,
    /// The person no longer wants this account here. At Gmail everything stays as it is.
    Forget(u16),
    /// Leaves a list with one call. Gives what their server answered, or that the call never left.
    Leave(String, Done),
    /// The person looks for this in one account or in all. Without a text they no longer do.
    Search(String, Option<u16>),
    Found { account: u16, search: u64, before: usize, path: String, reply: Reply },
}

/// A mail that the person writes. The marker is its Message-ID without the brackets, from the first word until it is sent.
pub struct Paper {
    pub account: u16,
    pub marker: String,
    pub raw: Vec<u8>,
    /// The conversation it answers, by Gmail's number.
    pub thread: Option<u64>,
    /// It was a draft at Gmail before this program knew it.
    pub old: bool,
    /// When the person wants to be told if nobody has answered, in seconds since 1970. 0 for not.
    pub remind: u32,
}

/// Takes the mail, or nothing if it cannot be had now.
pub type GiveMail = Box<dyn FnOnce(Option<&Message>) + Send>;
pub type GiveBytes = Box<dyn FnOnce(Option<Vec<u8>>) + Send>;

pub enum Tell {
    /// `new` has only what the person wants to hear about: unread mail from others that came into an Inbox after the start.
    News(News),
    /// The person changed these mails. With `true` they were only read, and a list of unread mail keeps them for now.
    Acted(Vec<Mail>, bool),
    Accounts(Vec<Account>),
    /// There are more or fewer of the person's own labels, or they have other names.
    Labels,
    /// Mails that were put off are back.
    Back(Vec<Mail>),
    /// All mails of other programs are done.
    Brought(Brought),
    /// The mail with this marker went out.
    Sent(String),
    /// It did not, or nobody knows. With what Gmail says about it, which may be nothing.
    Unsent(String, String),
    /// It is on its way already, so it can be neither changed nor held back.
    Late(String),
    /// Where the photo of the person with this address is.
    Face(String, String),
    /// Google no longer takes the key of this address.
    SignIn(String),
    /// This address has a good key now, for the first time or again.
    SignedIn(String),
    /// Signing in came to nothing. In words for the person.
    NotSignedIn(String),
    Doing(Doing),
    /// In words for the person.
    Trouble(String),
    /// The disk failed. What was told before may be wrong.
    Disk(String),
}

/// What goes on between this Mac and Gmail.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Doing {
    /// There is no network, or Gmail has not answered for a while.
    pub offline: bool,
    /// The person wanted to know whether there is new mail, and the answer is not complete yet.
    pub checking: bool,
    /// The search at Gmail is not over.
    pub searching: bool,
    /// So many mails are still to come, and so many are here.
    pub left: u64,
    pub here: u64,
    /// Gmail has not named all of them yet, so there will be more.
    pub listing: bool,
    /// So many mails of other programs are done, and so many there are.
    pub brought: u64,
    pub bringing: u64,
}

/// What the system around the engine does for it.
pub struct Around {
    pub send: Box<dyn Fn(Request, Done)>,
    pub tell: Box<dyn Fn(Tell)>,
    /// Keeps the keys in a safe place.
    pub keep: Box<dyn Fn(&Keys) -> bool>,
}

struct Own {
    account: Account,
    sync: Sync,
    key: String,
    token: String,
    /// When the token ends.
    ends: i64,
    asking: bool,
    /// Not before this time, in milliseconds.
    next: i64,
    /// When this account began to run. Older mail is no news.
    since: i64,
    troubles: u32,
    /// Google was asked for the photo of the person since the start.
    faced: bool,
}

pub struct Worker {
    store: Store,
    words: Arc<Words>,
    fed: u32,
    /// Mails before that one whose text came later.
    late: Vec<u32>,
    google: Option<Google>,
    keys: Keys,
    each: Vec<Own>,
    around: Around,
    back: Sender<Event>,
    online: bool,
    every: i64,
    /// The last trouble that the person was told about.
    told: String,
    undo: Option<Undo>,
    /// Who waits for a whole mail, so that it is fetched once for all of them.
    waiting: BTreeMap<(u16, u64), Vec<GiveMail>>,
    /// Mails that were sent or thrown away since the start. The outbox forgets them, and a late word from their window must not bring one back:
    /// it would go out twice.
    gone: HashSet<(u16, String)>,
    /// Mails whose calendar was asked for.
    inviting: HashSet<u32>,
    rules: Vec<Rule>,
    /// The highest number that an account had which is gone.
    last: u16,
    /// The number of the latest search. Answers to earlier ones count no more.
    search: u64,
    /// So many answers to it are still to come.
    looking: usize,
    /// When the person wanted to know whether there is new mail. 0 once they do.
    wondered: i64,
    /// What was told last, and when the mails were last counted, with the writes until then.
    doing: Doing,
    untold: bool,
    counted: (i64, u64),
    blocked: Vec<(String, u32)>,
    quiet: Vec<(String, u32)>,
    old: Old,
}

/// The daily round that takes the text of old mail off this Mac.
#[derive(Default)]
struct Old {
    /// When the next one begins, and how far this one is.
    next: i64,
    after: u32,
    /// The room is still to be given back to the disk.
    bulky: bool,
    /// Since when the person has not looked at the window. 0 while they do.
    away: i64,
}

/// Writing an older store anew takes a moment, so the person has to be away for so long.
const AWAY: i64 = 60_000;
/// So often Gmail is asked for changes while the person looks at the window, and while they do not, in milliseconds.
const FRONT: i64 = 5_000;
const BACK: i64 = 15_000;
const HOUR: i64 = 3_600_000;
/// How often memory goes back to the system while mail comes in.
const TIDY: Duration = Duration::from_secs(30);
/// So many mails of one account a search at Gmail brings here at once. The others come with the rest of the mail.
const MOST_FOUND: usize = 500;
/// Google's advice for one request.
const TOGETHER: usize = 50;
const MARK: &str = "part-of-mail";

/// Edison's colours for accounts, in its order.
pub const COLORS: [u32; 21] = [
    0xa1887f, 0x6d4c41, 0xffcc80, 0xfb8c00, 0xfff59d, 0xfdd835, 0xc5e1a5, 0x43a047, 0x80deea, 0x00acc1, 0xb3e5fc, 0x1e88e5, 0x9fa8da, 0x3949ab, 0xce93d8, 0x8e24aa,
    0xf48fb1, 0xec407a, 0xef9a9a, 0xe53935, 0xb0bec5,
];

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pictured {
    picture: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Profile {
    email_address: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Hits {
    messages: Vec<Hit>,
    next_page_token: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Hit {
    id: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct No {
    error: Why,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Why {
    message: String,
}

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as i64)
}

impl Worker {
    /// `back` leads to the receiver that `run` gets. Without `google` nothing goes out.
    pub fn new(store: Store, words: Arc<Words>, google: Option<Google>, keys: Keys, around: Around, back: Sender<Event>) -> Result<Self> {
        let mut this = Self { store, words, fed: 0, late: vec![], google, keys, each: vec![], around, back, online: true, every: FRONT, told: String::new(), undo: None, waiting: BTreeMap::new(), gone: HashSet::new(), inviting: HashSet::new(), rules: vec![], search: 0, looking: 0, wondered: 0, doing: Doing::default(), untold: true, counted: (0, u64::MAX), blocked: vec![], quiet: vec![], last: 0, old: Old::default() };
        if this.words.is_new() {
            this.store.feed_all()?;
        }
        let known = this.store.accounts()?;
        for account in known {
            let own = this.own(account);
            if own.key.is_empty() {
                let address = own.account.address.clone();
                (this.around.tell)(Tell::SignIn(address));
            }
        }
        // An address with a key and no account, for when the folder with the mail was thrown away.
        for address in this.keys.keys().cloned().collect::<Vec<_>>() {
            this.account(&address)?;
        }
        if this.google.is_some() && !this.each.is_empty() {
            this.tell_accounts();
        }
        Ok(this)
    }

    fn own(&mut self, account: Account) -> &mut Own {
        let key = self.keys.get(&account.address).cloned().unwrap_or_default();
        let mut sync = Sync::new(account.id);
        sync.every = self.every;
        self.each.push(Own { account, sync, key, token: String::new(), ends: 0, asking: false, next: 0, since: 0, troubles: 0, faced: false });
        self.each.last_mut().expect("just added")
    }

    /// Asks Google for the photo of the person who has this account.
    fn face(&self, account: u16) {
        if let (Some(google), Some(own)) = (&self.google, self.each.iter().find(|own| own.account.id == account)) {
            let (address, back) = (own.account.address.clone(), self.back.clone());
            (self.around.send)(google.face(&own.token), Box::new(move |reply| drop(back.send(Event::Face(address, reply)))));
        }
    }

    /// The account of an address, which is a new one if need be.
    fn account(&mut self, address: &str) -> Result<&mut Own> {
        if let Some(n) = self.each.iter().position(|own| own.account.address == address) {
            return Ok(&mut self.each[n]);
        }
        let id = self.each.iter().map(|own| own.account.id).max().unwrap_or(0).max(self.last) + 1;
        let account = Account { id, name: address.into(), address: address.into(), color: COLORS[self.each.len() % COLORS.len()], service: String::new() };
        self.store.add_account(&account)?;
        let own = self.own(account);
        own.next = 0;
        self.tell_accounts();
        Ok(self.each.last_mut().expect("just added"))
    }

    fn tell_accounts(&self) {
        (self.around.tell)(Tell::Accounts(self.each.iter().map(|own| own.account.clone()).collect()));
    }

    /// Runs as long as the program.
    pub fn run(&mut self, events: &Receiver<Event>) {
        while let Err(trouble) = self.work(events) {
            (self.around.tell)(Tell::Disk(trouble.to_string()));
            std::thread::sleep(Duration::from_secs(10));
            for own in &mut self.each {
                own.sync.again();
                (own.asking, own.next) = (false, 0);
            }
        }
    }

    fn work(&mut self, events: &Receiver<Event>) -> Result<()> {
        let mut wake = self.round(now())?;
        self.feed()?;
        let (mut tidied, mut speed) = ((Instant::now(), 0), Haste::Soon);
        haste(speed);
        // The words from last time are in now, which can change what a search finds.
        (self.around.tell)(Tell::News(News::default()));
        loop {
            let first = match events.recv_timeout(Duration::from_millis((wake - now()).max(0).cast_unsigned())) {
                Ok(event) => Some(event),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };
            for event in first.into_iter().chain(events.try_iter()) {
                // Mail that pours in can wait for a moment. The person cannot.
                let wanted = if matches!(event, Event::Answer(..) | Event::Answers(..)) { Haste::Later } else { Haste::Soon };
                if wanted != speed {
                    speed = wanted;
                    haste(speed);
                }
                self.take(event, now())?;
            }
            wake = self.round(now())?.min(self.clear(now())?);
            // Fetching takes far more room than what is kept of it.
            if self.store.writes() != tidied.1 && tidied.0.elapsed() > TIDY {
                crate::give_back();
                tidied = (Instant::now(), self.store.writes());
            }
        }
    }

    /// Once a day the text of mail that has grown old leaves this Mac, a little at a time. Says when to come back.
    pub fn clear(&mut self, now: i64) -> Result<i64> {
        if self.old.next == 0 {
            // The start of the app has enough to do.
            self.old.next = now + 5 * 60_000;
        }
        if self.old.next <= now {
            if self.old.after == 0 {
                // What the word index has only in memory would be read again from the text after a restart.
                self.store.fed(&self.words.flush()?)?;
            }
            if self.store.trim(now, &mut self.old.after, 200)? {
                return Ok(now + 20);
            }
            self.old = Old { next: now + 24 * HOUR, after: 0, bulky: true, away: self.old.away };
            self.store.shrink(false)?;
        }
        if !self.old.bulky || self.old.away == 0 {
            return Ok(self.old.next);
        }
        if now < self.old.away + AWAY {
            return Ok(self.old.away + AWAY);
        }
        self.old.bulky = false;
        self.store.shrink(true)?;
        Ok(self.old.next)
    }

    /// Says what goes on, if that is something else than before.
    fn tell_doing(&mut self, now: i64) -> Result<()> {
        // Counting takes a moment, and nobody reads faster than this.
        const PAUSE: i64 = 1_000;
        let mut doing = self.doing;
        if self.store.writes() != self.counted.1 && now - self.counted.0 >= PAUSE {
            self.counted = (now, self.store.writes());
            (doing.left, doing.here, doing.listing) = self.store.progress()?;
            let brought = self.store.brought()?;
            (doing.brought, doing.bringing) = (brought.came + brought.there + brought.failed, brought.all);
            if brought.all > 0 && brought.is_over() {
                self.store.end_bringing()?;
                (doing.brought, doing.bringing) = (0, 0);
                (self.around.tell)(Tell::Brought(brought));
            }
        }
        let with_key = || self.each.iter().filter(|own| !own.key.is_empty());
        doing.offline = !self.online || with_key().next().is_some() && with_key().all(|own| own.troubles.max(own.sync.troubles()) > 2);
        doing.searching = self.looking > 0;
        doing.checking = self.wondered > 0 && !doing.offline && now - self.wondered < 30_000 && with_key().any(|own| own.sync.checked < self.wondered);
        if !doing.checking {
            self.wondered = 0;
        }
        if doing != self.doing || self.untold {
            self.untold = false;
            self.doing = doing;
            (self.around.tell)(Tell::Doing(doing));
        }
        Ok(())
    }

    /// Sends what is due and says when to come back.
    pub fn round(&mut self, now: i64) -> Result<i64> {
        self.tell_doing(now)?;
        let mut wake = now + HOUR;
        let (back, next) = self.store.back((now / 1000) as u32, |account| self.each.iter().find(|own| own.account.id == account).map_or(0, |own| own.sync.checked / 1000))?;
        if !back.is_empty() {
            self.hurry(None);
            (self.around.tell)(Tell::Back(back));
        }
        if let Some(next) = next {
            wake = wake.min(i64::from(next) * 1000);
        }
        let Some(google) = self.google.as_ref().filter(|_| self.online) else { return Ok(wake) };
        let mut questions = vec![];
        for own in self.each.iter_mut().filter(|own| !own.asking && !own.key.is_empty()) {
            if own.since == 0 {
                own.since = now;
            }
            if own.next <= now && own.ends <= now + 60_000 {
                own.asking = true;
                let (id, back) = (own.account.id, self.back.clone());
                (self.around.send)(google.refresh(&own.key), Box::new(move |reply| drop(back.send(Event::Token(id, reply)))));
                continue;
            }
            if own.next <= now {
                while let Some(call) = own.sync.next(&mut self.store, now)? {
                    if call.path.starts_with("history?") || call.path == "profile" {
                        questions.push((own.account.id, call.number, call.path, own.token.clone()));
                        continue;
                    }
                    let (id, back) = (own.account.id, self.back.clone());
                    let Call { number, method, path, body, raw } = call;
                    let (api, token, body) = (&google.api_uri, own.token.clone(), body.map(String::into_bytes));
                    let request = match raw {
                        None => Request { method, url: format!("{api}/gmail/v1/users/me/{path}"), token, kind: "application/json", body },
                        // Mails go up as they are, which allows large ones and saves a quarter of the bytes.
                        Some(raw) => Request {
                            method, url: format!("{api}/upload/gmail/v1/users/me/{path}{}uploadType=multipart", if path.contains('?') { '&' } else { '?' }), token, kind: "multipart/related; boundary=part-of-mail",
                            body: Some([
                                format!("--{MARK}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n").as_bytes(), &body.unwrap_or_default(),
                                format!("\r\n--{MARK}\r\nContent-Type: message/rfc822\r\n\r\n").as_bytes(), &raw, format!("\r\n--{MARK}--\r\n").as_bytes(),
                            ].concat()),
                        },
                    };
                    (self.around.send)(request, Box::new(move |reply| drop(back.send(Event::Answer(id, number, reply)))));
                }
                own.next = own.sync.until(now);
            }
            wake = wake.min(own.next);
        }
        for some in questions.chunks(TOGETHER) {
            let (calls, back) = (some.iter().map(|(id, number, ..)| (*id, *number)).collect(), self.back.clone());
            let mut body = String::new();
            for (n, (_, _, path, token)) in some.iter().enumerate() {
                let _ = write!(body, "--{MARK}\r\nContent-Type: application/http\r\nContent-ID: <{n}>\r\n\r\nGET /gmail/v1/users/me/{path} HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n\r\n");
            }
            let _ = write!(body, "--{MARK}--\r\n");
            let request = Request {
                method: Method::Post, url: format!("{}/batch/gmail/v1", google.api_uri), token: String::new(), kind: "multipart/mixed; boundary=part-of-mail", body: Some(body.into_bytes()),
            };
            (self.around.send)(request, Box::new(move |reply| drop(back.send(Event::Answers(calls, reply)))));
        }
        Ok(wake)
    }

    pub fn take(&mut self, event: Event, now: i64) -> Result<()> {
        match event {
            Event::Answer(id, number, reply) => self.answer(id, number, &reply, now)?,
            Event::Answers(calls, reply) => {
                for ((id, number), reply) in calls.iter().zip(apart(&reply, calls.len())) {
                    self.answer(*id, *number, &reply, now)?;
                    if let Reply::Answer(403, body) = &reply
                        && !reply.is_refused_for_now()
                        && let Some(own) = self.each.iter_mut().find(|own| own.account.id == *id)
                    {
                        // Such as a client that may not use the Gmail API. Asking again soon does not help.
                        own.next = now + 60_000;
                        let trouble = format!("{}: {}", own.account.address, why(body));
                        self.trouble(trouble);
                    }
                }
            }
            Event::Token(id, reply) => {
                let Some(own) = self.each.iter_mut().find(|own| own.account.id == id) else { return Ok(()) };
                own.asking = false;
                match &reply {
                    Reply::Answer(200, body) if let Ok(token) = serde_json::from_slice::<Token>(body) => {
                        let has_face = token.has_face() && !std::mem::replace(&mut own.faced, true);
                        (own.token, own.ends, own.next, own.troubles) = (token.access_token, now + token.expires_in * 1000, 0, 0);
                        if has_face {
                            self.face(id);
                        }
                    }
                    Reply::Answer(400 | 401, body) if String::from_utf8_lossy(body).contains("invalid_grant") => {
                        own.key.clear();
                        (self.around.tell)(Tell::SignIn(own.account.address.clone()));
                    }
                    _ => {
                        own.next = now + (1_000 << own.troubles.min(6)).min(60_000);
                        own.troubles += 1;
                    }
                }
            }
            Event::Code(google, code) => {
                let back = self.back.clone();
                (self.around.send)(google.exchange(&code), Box::new(move |reply| drop(back.send(Event::Exchanged(reply)))));
                self.google = Some(google);
            }
            Event::Exchanged(reply) => match &reply {
                Reply::Answer(200, body) if let Some(token) = serde_json::from_slice::<Token>(body).ok().filter(Token::is_enough) => {
                    let api = self.google.as_ref().map_or("", |google| &google.api_uri);
                    let request = Request { method: Method::Get, url: format!("{api}/gmail/v1/users/me/profile"), token: token.access_token.clone(), kind: "", body: None };
                    let back = self.back.clone();
                    (self.around.send)(request, Box::new(move |reply| drop(back.send(Event::Known(token, reply)))));
                }
                Reply::Answer(200, _) => self.not_signed_in("Google's page has a box that lets Mailwoot read and send your mail. Please try again and leave it ticked."),
                Reply::Unsent | Reply::Lost => self.not_signed_in("Google could not be reached. Look at the internet connection of this Mac and try again."),
                Reply::Answer(..) => self.not_signed_in("Google did not finish signing in. Please try again."),
            },
            Event::Known(token, reply) => {
                let address = match &reply {
                    Reply::Answer(200, body) => serde_json::from_slice::<Profile>(body).unwrap_or_default().email_address,
                    _ => String::new(),
                };
                if address.is_empty() {
                    let reason = if let Reply::Answer(_, body) = &reply { why(body) } else { "There was no answer.".into() };
                    self.not_signed_in(&reason);
                    return Ok(());
                }
                self.keys.insert(address.clone(), token.refresh_token.clone());
                if !(self.around.keep)(&self.keys) {
                    self.trouble(format!("macOS did not keep the sign-in of {address}. Everything works now, but after the next start Mailwoot asks you to sign in again."));
                }
                let has_face = token.has_face();
                let own = self.account(&address)?;
                own.faced = has_face;
                let id = own.account.id;
                (own.key, own.token, own.ends, own.next) = (token.refresh_token, token.access_token, now + token.expires_in * 1000, 0);
                own.sync.poke();
                // Its mail is still to come, and that is known at once.
                self.counted = (1, u64::MAX);
                if has_face {
                    self.face(id);
                }
                (self.around.tell)(Tell::SignedIn(address));
            }
            Event::Face(address, reply) => {
                if let Reply::Answer(200, body) = &reply && let Ok(Pictured { picture }) = serde_json::from_slice(body) && !picture.is_empty() {
                    (self.around.tell)(Tell::Face(address, picture));
                }
            }
            Event::Front(front) => {
                self.every = if front { FRONT } else { BACK };
                self.old.away = if front { 0 } else { now };
                self.each.iter_mut().for_each(|own| own.sync.every = self.every);
                if front {
                    self.poke();
                }
            }
            Event::Check => {
                self.wondered = now;
                self.poke();
            }
            Event::Online(online) => {
                self.online = online;
                self.poke();
            }
            Event::Act(mails, action) => {
                let (changed, undo) = self.store.act(&mails, action)?;
                // Opening a mail must not stand in the way of taking back what was done before it.
                let read = action == Action::Read;
                if !read && !changed.is_empty() {
                    self.undo = Some(undo);
                }
                if !read || !changed.is_empty() {
                    self.acted(changed, read);
                }
            }
            Event::Reached(then) => then(),
            Event::Undo => {
                if let Some(undo) = self.undo.take() {
                    let changed = self.store.undo(&undo)?;
                    self.acted(changed, false);
                }
            }
            Event::Write(paper, after) => {
                let Paper { account, marker, raw, thread, old, remind } = paper;
                let late = self.gone.contains(&(account, marker.clone()));
                if late || self.store.write(&Written { account, raw: &raw, marker: &marker, thread, old, remind }, after)?.is_none() {
                    (self.around.tell)(Tell::Late(marker));
                }
                self.hurry(Some(account));
            }
            Event::Hold(account, marker) => {
                let held = match self.store.outgoing(account, &marker)? {
                    Some(id) => self.store.take_back(id)?,
                    None => false,
                };
                if !held {
                    (self.around.tell)(Tell::Late(marker));
                }
                self.hurry(Some(account));
            }
            Event::Away(account, marker) => {
                if let Some(id) = self.store.outgoing(account, &marker)? {
                    self.store.throw_away(id)?;
                }
                self.gone.insert((account, marker));
                self.hurry(Some(account));
            }
            Event::Whole(mail, give) => {
                let Ok((account, gmail)) = self.store.gmail(mail) else {
                    give(None);
                    return Ok(());
                };
                let waiting = self.waiting.entry((account, gmail)).or_default();
                waiting.push(give);
                if waiting.len() == 1 {
                    if let Some(own) = self.each.iter_mut().find(|own| own.account.id == account) {
                        own.sync.spend(60.0, now);
                    }
                    let back = self.back.clone();
                    self.get(account, &format!("messages/{gmail:x}?format=full"), Box::new(move |reply| drop(back.send(Event::Parts(account, gmail, reply)))));
                }
            }
            Event::Parts(account, gmail, reply) => {
                let mail = if let Reply::Answer(200, body) = &reply { serde_json::from_slice::<Message>(body).ok() } else { None };
                // Of old mail only the head was here. Its text stays until the next round of the day.
                if let Some(message) = &mail
                    && let Some(id) = self.store.complete(account, gmail, message)?
                {
                    self.late.push(id);
                    self.feed()?;
                    self.show_again(id)?;
                }
                for give in self.waiting.remove(&(account, gmail)).unwrap_or_default() {
                    give(mail.as_ref());
                }
            }
            Event::Bytes(mail, at, give) => match self.store.gmail(mail) {
                Ok((account, gmail)) => self.get(account, &format!("messages/{gmail:x}/attachments/{at}"), Box::new(move |reply| {
                    give(if let Reply::Answer(200, body) = &reply { attached(body) } else { None });
                })),
                Err(_) => give(None),
            },
            Event::Raw(mail, give) => match self.store.gmail(mail) {
                Ok((account, gmail)) => self.get(account, &format!("messages/{gmail:x}?format=raw"), Box::new(move |reply| {
                    give(if let Reply::Answer(200, body) = &reply { crate::message::raw(body) } else { None });
                })),
                Err(_) => give(None),
            },
            Event::Invite(mail) => {
                self.inviting.remove(&mail);
                self.invite(mail)?;
            }
            Event::Invited(mail, reply) => {
                match &reply {
                    Reply::Answer(200, body) if self.store.event_at(mail)?.is_some_and(|at| at.is_empty()) => {
                        let (calendar, at) = serde_json::from_slice::<Message>(body).map(|whole| whole.event()).unwrap_or_default();
                        self.store.set_event(mail, &calendar, &at)?;
                        if calendar.is_empty() && !at.is_empty() {
                            self.inviting.remove(&mail);
                            self.invite(mail)?;
                        }
                    }
                    Reply::Answer(200, body) => self.store.set_event(mail, &String::from_utf8_lossy(&attached(body).unwrap_or_default()), "")?,
                    // It stays among those that were asked for, so nobody asks again until the person looks at it.
                    Reply::Answer(400 | 404, _) => self.store.forget_event_at(mail)?,
                    _ => _ = self.inviting.remove(&mail),
                }
                if self.store.event(mail).is_some_and(|event| !event.0.is_empty()) {
                    self.show_again(mail)?;
                }
            }
            Event::Said(mail, said) => {
                self.store.said(mail, said)?;
                self.show_again(mail)?;
            }
            Event::Label(account, id, name) => {
                let (method, path) = match (&id, &name) {
                    (None, _) => (Method::Post, "labels".into()),
                    (Some(id), Some(_)) => (Method::Patch, format!("labels/{id}")),
                    (Some(id), None) => (Method::Delete, format!("labels/{id}")),
                };
                let body = name.map(|name| serde_json::json!({ "name": name }).to_string().into_bytes());
                let back = self.back.clone();
                self.call(account, method, &path, body, Box::new(move |reply| drop(back.send(Event::Labelled(account, reply)))));
            }
            Event::Labelled(account, reply) => {
                match &reply {
                    Reply::Answer(200..300, _) => {}
                    Reply::Answer(_, body) => (self.around.tell)(Tell::Trouble(format!("Gmail did not change the label. {}", why(body)))),
                    _ => (self.around.tell)(Tell::Trouble("The label could not be changed, because Gmail did not answer. Please try again when the Mac is online.".into())),
                }
                self.each.iter_mut().filter(|own| own.account.id == account).for_each(|own| own.sync.relabel());
                self.hurry(Some(account));
            }
            Event::Blocked(all) => self.blocked = all,
            Event::Quiet(all) => self.quiet = all.into_iter().map(|who| (who, 0)).collect(),
            Event::Bring(account, mails) => {
                self.store.bring(account, &mails)?;
                self.hurry(None);
            }
            Event::StopBringing => self.store.stop_bringing()?,
            Event::Rules(all) => self.rules = all,
            Event::Rule(mails, rule) => {
                let (changed, undo) = self.carry_out(&mails, &rule)?;
                if !changed.is_empty() {
                    self.undo = Some(undo);
                    self.acted(changed, false);
                }
            }
            Event::Forget(id) => {
                let Some(n) = self.each.iter().position(|own| own.account.id == id) else { return Ok(()) };
                let address = self.each[n].account.address.clone();
                match self.store.forget(id)? {
                    None => (self.around.tell)(Tell::Trouble(format!("{address} was not removed, because a mail written there has not reached Gmail yet. Look among its drafts, and try again when it is there."))),
                    Some(gone) => {
                        self.each.remove(n);
                        // An answer to the old account that is still on its way must not reach a new one.
                        self.last = self.last.max(id);
                        self.undo = None;
                        self.keys.remove(&address);
                        if !(self.around.keep)(&self.keys) {
                            self.trouble(format!("macOS did not let Mailwoot take the key of {address} out of the Keychain. Remove it at myaccount.google.com/permissions."));
                        }
                        (self.around.tell)(Tell::News(News { gone, ..News::default() }));
                        self.tell_accounts();
                    }
                }
            }
            Event::Leave(url, give) => {
                if !self.online || !url.starts_with("https://") {
                    give(Reply::Unsent);
                    return Ok(());
                }
                let request = Request { method: Method::Post, url, token: String::new(), kind: "application/x-www-form-urlencoded", body: Some(b"List-Unsubscribe=One-Click".to_vec()) };
                (self.around.send)(request, give);
            }
            Event::Search(text, account) => {
                (self.search, self.looking) = (self.search + 1, 0);
                // Told in any case, because whoever asked takes it for going on until then.
                self.untold = true;
                self.store.calm()?;
                if !text.is_empty() {
                    let path = format!("messages?maxResults=100&{}", form(&[("q", &text)]));
                    let all: Vec<u16> = self.each.iter().map(|own| own.account.id).filter(|id| account.is_none_or(|one| one == *id)).collect();
                    self.looking = all.len();
                    all.into_iter().for_each(|id| self.look(id, 0, path.clone()));
                }
            }
            Event::Found { account, search, before, path, reply } => {
                let found: Hits = if let Reply::Answer(200, body) = &reply { serde_json::from_slice(body).unwrap_or_default() } else { Hits::default() };
                if search != self.search {
                    return Ok(());
                }
                let mails: Vec<u64> = found.messages.iter().filter_map(|hit| number(&hit.id)).collect();
                if self.store.want(account, &mails, before)? > 0 && let Some(own) = self.each.iter_mut().find(|own| own.account.id == account) {
                    own.next = 0;
                }
                let before = before + mails.len();
                if let Some(page) = found.next_page_token.filter(|_| before < MOST_FOUND) {
                    let path = path.split("&pageToken").next().unwrap_or_default();
                    self.look(account, before, format!("{path}&pageToken={page}"));
                } else {
                    self.looking = self.looking.saturating_sub(1);
                }
            }
        }
        Ok(())
    }

    /// Something of this account, or of all, may be due now.
    fn hurry(&mut self, account: Option<u16>) {
        self.each.iter_mut().filter(|own| account.is_none_or(|account| own.account.id == account)).for_each(|own| own.next = 0);
    }

    /// Tells the window at once, and Gmail as soon as there is a way.
    fn acted(&mut self, changed: Vec<Mail>, read: bool) {
        for own in self.each.iter_mut().filter(|own| changed.iter().any(|mail| mail.account == own.account.id)) {
            own.next = 0;
        }
        (self.around.tell)(Tell::Acted(changed, read));
    }

    /// Asks Gmail for older mail that fits the search, which may not be here yet.
    fn look(&self, account: u16, before: usize, path: String) {
        let (back, search) = (self.back.clone(), self.search);
        self.get(account, &path.clone(), Box::new(move |reply| drop(back.send(Event::Found { account, search, before, path, reply }))));
    }

    /// Gmail gives the calendar of an invitation apart from its mail. The ones of the last weeks come before anybody looks.
    fn invites(&mut self) -> Result<()> {
        for mail in self.store.absent(when::now().saturating_sub(60 * 86_400))? {
            if self.inviting.insert(mail) {
                self.ask_invite(mail)?;
            }
        }
        Ok(())
    }

    fn invite(&mut self, mail: u32) -> Result<()> {
        if self.inviting.insert(mail) { self.ask_invite(mail) } else { Ok(()) }
    }

    fn ask_invite(&self, mail: u32) -> Result<()> {
        let (Some(at), Ok((account, gmail))) = (self.store.event_at(mail)?, self.store.gmail(mail)) else { return Ok(()) };
        let path = if at.is_empty() { format!("messages/{gmail:x}?format=full") } else { format!("messages/{gmail:x}/attachments/{at}") };
        let back = self.back.clone();
        self.get(account, &path, Box::new(move |reply| drop(back.send(Event::Invited(mail, reply)))));
        Ok(())
    }

    /// Something in this mail is new although its flags are not.
    fn show_again(&self, mail: u32) -> Result<()> {
        (self.around.tell)(Tell::News(News { changed: vec![self.store.mail(mail)?], filled: vec![mail], ..News::default() }));
        Ok(())
    }

    /// Reads something at Gmail that has nothing to do with what is kept here.
    fn get(&self, account: u16, path: &str, done: Done) {
        self.call(account, Method::Get, path, None, done);
    }

    fn call(&self, account: u16, method: Method, path: &str, body: Option<Vec<u8>>, done: Done) {
        let own = self.each.iter().find(|own| own.account.id == account && !own.token.is_empty());
        let (Some(google), Some(own)) = (self.google.as_ref().filter(|_| self.online), own) else { return done(Reply::Unsent) };
        let url = format!("{}/gmail/v1/users/me/{path}", google.api_uri);
        (self.around.send)(Request { method, url, token: own.token.clone(), kind: if body.is_some() { "application/json" } else { "" }, body }, done);
    }

    /// Asks all accounts for changes now.
    fn poke(&mut self) {
        for own in &mut self.each {
            own.sync.poke();
            (own.next, own.troubles) = (0, 0);
        }
    }

    fn answer(&mut self, id: u16, number: u64, reply: &Reply, now: i64) -> Result<()> {
        let Some(own) = self.each.iter_mut().find(|own| own.account.id == id) else { return Ok(()) };
        if matches!(reply, Reply::Answer(401, _)) {
            own.ends = 0;
        }
        own.next = 0;
        own.sync.answer(&mut self.store, number, reply, now)?;
        let mut news = std::mem::take(&mut own.sync.news);
        self.late.extend(&news.filled);
        let since = own.since;
        let is_news = |mail: &Mail| mail.flags & (INBOX | UNREAD | SENT) == INBOX | UNREAD && i64::from(mail.date) * 1000 >= since;
        for (whose, action, need) in [(&self.blocked, Action::Trash, INBOX), (&self.quiet, Action::Read, LIST | UNREAD)] {
            let theirs: Vec<u32> = news.changed.iter().filter(|mail| mail.flags & need == need && news.new.contains(&mail.id) && self.is_from(whose, mail)).map(|mail| mail.id).collect();
            if !theirs.is_empty() {
                for mail in self.store.act(&theirs, action)?.0 {
                    news.changed.retain(|one| one.id != mail.id);
                    news.changed.push(mail);
                }
            }
        }
        let address = self.each.iter().find(|own| own.account.id == id).map(|own| own.account.address.clone()).unwrap_or_default();
        // The clocks of this Mac and of Gmail may differ by some minutes. Mail that was here before is never among these.
        let ours = |rule: &Rule, mail: &Mail| mail.date.saturating_add(300) >= rule.since && mail.flags & (SENT | DRAFT | SPAM | TRASH | GONE) == 0 && news.new.contains(&mail.id);
        let rules: Vec<(Rule, Vec<u32>)> = self.rules.iter().filter(|rule| rule.account.is_empty() || rule.account.eq_ignore_ascii_case(&address))
            .map(|rule| (rule.clone(), news.changed.iter().filter(|mail| ours(rule, mail)).map(|mail| mail.id).collect())).filter(|(_, mails): &(_, Vec<u32>)| !mails.is_empty()).collect();
        if !rules.is_empty() {
            self.feed()?;
        }
        for (rule, mails) in rules {
            let fits = rule.fits(&self.words, &mails);
            for mail in self.carry_out(&fits, &rule)?.0 {
                news.changed.retain(|one| one.id != mail.id);
                news.changed.push(mail);
            }
        }
        let came: Vec<Mail> = news.changed.iter().filter(|mail| news.new.contains(&mail.id)).cloned().collect();
        for mail in self.store.answered(&came)? {
            news.changed.retain(|one| one.id != mail.id);
            news.changed.push(mail);
        }
        news.new.retain(|id| news.changed.iter().any(|mail| mail.id == *id && is_news(mail)));
        for post in std::mem::take(&mut news.posts) {
            (self.around.tell)(match post {
                Post::Sent(marker) => {
                    self.gone.insert((id, marker.clone()));
                    Tell::Sent(marker)
                }
                Post::Stuck(marker, answer) => Tell::Unsent(marker, why(answer.as_bytes())),
            });
        }
        if news.told.iter().any(|told| told.label != "UNREAD") {
            self.trouble("Gmail did not accept a change. The list shows the mail as it is at Gmail.".into());
        }
        if news.labels {
            (self.around.tell)(Tell::Labels);
        }
        if !news.changed.is_empty() || !news.filled.is_empty() || !news.gone.is_empty() {
            self.feed()?;
            (self.around.tell)(Tell::News(news));
        }
        self.invites()?;
        Ok(())
    }

    /// Whether a mail is from one of these.
    fn is_from(&self, whose: &[(String, u32)], mail: &Mail) -> bool {
        if whose.is_empty() || mail.flags & SENT != 0 {
            return false;
        }
        let from = self.store.head(mail.id).map(|head| head.from).unwrap_or_default();
        let Some((_, address)) = addresses(&from).into_iter().next() else { return false };
        whose.iter().any(|(who, since)| mail.date >= *since && fits(who, &address))
    }

    /// Does with these mails what a rule says. The last state of each stands last.
    fn carry_out(&mut self, mails: &[u32], rule: &Rule) -> Result<(Vec<Mail>, Undo)> {
        let (mut changed, mut undo) = (vec![], Undo::default());
        for action in &rule.actions {
            let (more, back) = self.store.act(mails, *action)?;
            changed.extend(more);
            undo = undo.after(back);
        }
        if !rule.label.is_empty() {
            for own in &self.each {
                let label = self.store.labels(own.account.id)?.into_iter().find(|label| label.2.eq_ignore_ascii_case(&rule.label));
                let theirs: Vec<u32> = mails.iter().copied().filter(|mail| self.store.mail(*mail).is_ok_and(|mail| mail.account == own.account.id)).collect();
                if let Some((label, ..)) = label.filter(|_| !theirs.is_empty()) {
                    let (more, back) = self.store.act(&theirs, Action::Label(label))?;
                    changed.extend(more);
                    undo = undo.after(back);
                }
            }
        }
        Ok((changed, undo))
    }

    /// Hands the words of new mails to the search.
    fn feed(&mut self) -> Result<()> {
        self.words.fill(|kept| {
            if !kept.is_empty() {
                self.store.fed(kept)?;
            }
            let late = std::mem::take(&mut self.late);
            for mail in late.iter().filter(|mail| **mail <= self.fed) {
                self.store.feed(&self.words, &mut (mail - 1), 1)?;
            }
            Ok(self.store.feed(&self.words, &mut self.fed, 1000)? > 0 || !late.is_empty())
        })
    }

    fn not_signed_in(&self, why: &str) {
        (self.around.tell)(Tell::NotSignedIn(why.into()));
    }

    /// The same trouble again is not worth another word.
    fn trouble(&mut self, trouble: String) {
        if self.told != trouble {
            (self.around.tell)(Tell::Trouble(trouble.clone()));
            self.told = trouble;
        }
    }
}

/// Whether an address is this one, or lies in the domain that follows the `@`, or in one under it.
pub fn fits(who: &str, address: &str) -> bool {
    match who.strip_prefix('@') {
        Some(domain) => address.rsplit_once('@').is_some_and(|(_, own)| own == domain || own.strip_suffix(domain).is_some_and(|sub| sub.ends_with('.'))),
        None => who == address,
    }
}

fn why(body: &[u8]) -> String {
    serde_json::from_slice::<No>(body).unwrap_or_default().error.message
}

/// The answers in one. Without the one that belongs to a call, that call counts as lost.
fn apart(reply: &Reply, count: usize) -> Vec<Reply> {
    let Reply::Answer(200, body) = reply else { return vec![reply.clone(); count] };
    let mut all = vec![Reply::Lost; count];
    let text = String::from_utf8_lossy(body);
    let mark = text.trim_start().lines().next().filter(|mark| mark.starts_with("--")).unwrap_or("--");
    for part in text.split(mark) {
        let mut parts = part.splitn(3, "\r\n\r\n");
        let (Some(head), Some(status), Some(json)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let n = head.split_once("<response-").and_then(|(_, rest)| rest.split_once('>')?.0.parse::<usize>().ok());
        let code = status.split(' ').nth(1).and_then(|code| code.parse().ok());
        if let (Some(slot), Some(code)) = (n.and_then(|n| all.get_mut(n)), code) {
            *slot = Reply::Answer(code, json.trim_end().into());
        }
    }
    all
}
