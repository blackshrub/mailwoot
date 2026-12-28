//! Runs all accounts on one thread that sleeps until something is due. The questions "what changed?" of all accounts go out in one request,
//! so 21 accounts cost the network and the battery as much as one.
use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::fmt::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rustls::ClientConfig;
use serde::Deserialize;

use crate::changes::{Action, Undo};
use crate::google::{Code, Google, Token, form};
use crate::imap::find::{self, MICROSOFT, Why as WhyNot};
use crate::imap::office::Office;
use crate::imap::{Pass, Secret, Service, wire};
use crate::invite::Said;
use crate::index::{DRAFT, GONE, INBOX, LIST, Mail, SENT, SPAM, TRASH, UNREAD};
use crate::message::{Message, attached, number};
use crate::microsoft::{self, Microsoft, Way};
use crate::outbox::{Post, Written};
use crate::people::addresses;
use crate::query::{self, Context};
use crate::rule::Rule;
use crate::bring::{Brought, Found};
use crate::store::{Account, Store};
use crate::sync::{Call, Method, News, Reply, Sync};
use crate::when;
use crate::words::Words;
use crate::{Haste, haste};

mod files;

pub use files::Reader;

pub struct Request {
    pub method: Method,
    pub url: String,
    /// Who asks. Empty when the body says so.
    pub token: String,
    pub kind: &'static str,
    pub body: Option<Vec<u8>>,
    /// Other headers.
    pub more: Vec<(&'static str, String)>,
}

pub type Done = Box<dyn FnOnce(Reply) + Send>;

/// The key of each address, which Google gave when the person signed in. For other services it is a `Pass`. An empty one is to be forgotten.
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
    /// The person wants the mail of this address here, with this password. The servers are found, unless the person names them.
    Join(String, String, Option<Service>),
    /// The two steps of signing in with Microsoft.
    Admit(Microsoft, Way, Code),
    Admitted(Way, Reply),
    /// The keys that macOS did not give yet when the program started.
    Unlocked(Keys),
    /// What became of the try with this number. With the key for the next hour, and when it ends.
    Joined(u64, String, std::result::Result<Pass, WhyNot>, Option<(String, i64)>),
    /// The person does not want to wait for that any more.
    Unjoin,
    /// A page that is open to everybody.
    Fetch(String, Done),
    /// The mail service of an account that answers over HTTP is asked this.
    Ask(Request, Done),
    /// The service of this account says that something changed.
    Stirred(u16),
    /// Where Google has the photo of this address.
    Face(String, Reply),
    /// The person looks at the window, or no longer does.
    Front(bool),
    /// The person wants to know now whether there is new mail.
    Check,
    /// The Mac has slept. The time to wait did not go on meanwhile, and the connections of before are dead.
    Woke,
    Online(bool),
    /// The person does something with these mails.
    Act(Vec<u32>, Action),
    /// Takes the last of these back.
    Undo,
    /// What the person does next with some mails has this number.
    Name(u32),
    /// Takes back what has this number, whatever was done after it.
    TakeBack(u32),
    /// Is called when everything that was told before is done.
    Reached(Box<dyn FnOnce() + Send>),
    /// The mail as the person has written it so far. It leaves at this time, in milliseconds since 1970, or stays a draft without one.
    Write(Paper, Option<i64>),
    /// The mail with this marker shall not leave yet, and is a draft again.
    Hold(u16, String),
    /// The person threw it away. The number is the draft in the lists that it was opened from.
    Away(u16, String, Option<u32>),
    /// They took that back.
    Keep(u16, String),
    /// The whole mail as Gmail has it, with its headers and files.
    Whole(u32, GiveMail),
    Parts(u16, u64, Reply),
    /// A file of this mail, by the name under which Gmail keeps it.
    Bytes(u32, String, GiveBytes),
    /// The three steps of reading the files of a mail: what it has, the bytes of one, and what that one says.
    Listed(u32, Reply),
    Brought(u32, Reply),
    Read(u32, Option<String>),
    /// Whether the way into the net costs money by the byte. What nobody asked for waits then.
    Dear(bool),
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
    /// The person no longer wants this account here. The mail at the service stays as it is, and Google takes back what it allowed.
    Forget(u16),
    /// The person wants none of the accounts here any more, and the program ends after this. Gives the addresses that Google still lets in.
    ForgetAll(GiveLeft),
    /// Google still lets Mailwoot in to these, although they are gone from here.
    StillOpen(Vec<String>),
    /// Asks whether the mail services have everything that the person did here, so that nothing is lost when this copy goes.
    Settled(Box<dyn FnOnce(bool) + Send>),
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
    /// The draft in the lists that it was opened from.
    pub from: Option<u32>,
    /// When the person wants to be told if nobody has answered, in seconds since 1970. 0 for not.
    pub remind: u32,
}

/// Takes the mail, or nothing if it cannot be had now.
pub type GiveMail = Box<dyn FnOnce(Option<&Message>) + Send>;
pub type GiveBytes = Box<dyn FnOnce(Option<Vec<u8>>) + Send>;
pub type GiveLeft = Box<dyn FnOnce(Vec<String>) + Send>;

/// Why a mail stays here whose account was taken off this Mac.
pub const NO_ACCOUNT: &str = "no account";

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
    /// A draft could not be saved. The same with what Gmail says about it.
    Unkept(String, String),
    /// It is on its way already, so it can be neither changed nor held back.
    Late(String),
    /// Where the photo of the person with this address is, or nothing for an account that was added before Mailwoot asked Google for it.
    Face(String, String),
    /// Google no longer takes the key of this address.
    SignIn(String),
    /// This address has a good key now, for the first time or again.
    SignedIn(String),
    /// Signing in came to nothing. In words for the person.
    NotSignedIn(String),
    /// The same for an address with a password or at Microsoft.
    NotJoined(String, WhyNot),
    Doing(Doing),
    /// The service found these for a search, which may be mails that are still to come. With `means` they fit what the sentence means.
    Fits { text: String, account: u16, mails: Vec<u64>, means: bool },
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
    /// Whether these certificates prove that this is the host. See `wire::Trust`.
    pub trust: fn(&[&[u8]], &str) -> bool,
    pub microsoft: Option<Microsoft>,
    /// Where files about the folders of other services than Gmail may lie.
    pub dir: PathBuf,
    /// Reads the words inside of a file. Without it a search knows only the names of files.
    pub read: Option<Reader>,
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
    /// Shortly before this account began to run. Older mail is no news.
    since: i64,
    troubles: u32,
    /// Google was asked for the photo of the person since the start.
    faced: bool,
    /// Only for services other than Gmail.
    pass: Option<Pass>,
    office: Option<Office>,
    /// So often the service has refused the key, one after the other, and from when on the next no counts.
    refused: (u32, i64),
}

impl Own {
    /// The address and the key, when this account is at Google and signed in.
    fn at_google(&self) -> Option<(String, String)> {
        (self.pass.is_none() && self.account.service.is_empty() && !self.key.is_empty()).then(|| (self.account.address.clone(), self.key.clone()))
    }
}

/// What to say when Google could not be told that these accounts are gone from here.
pub fn still_open(left: &[String]) -> String {
    format!("Google could not be told that Mailwoot no longer needs {}. To end its access, remove Mailwoot at myaccount.google.com/connections.", left.join(", "))
}

pub struct Worker {
    store: Store,
    words: Arc<Words>,
    fed: u32,
    /// Mails before that one whose text came later.
    late: Vec<u32>,
    google: Option<Google>,
    /// Made for the first account that needs it.
    config: Option<Arc<ClientConfig>>,
    /// The number of the latest try to add an account with a password.
    joining: u64,
    keys: Keys,
    each: Vec<Own>,
    around: Around,
    back: Sender<Event>,
    online: bool,
    every: i64,
    /// The last trouble that the person was told about.
    told: String,
    /// What was done last, with its number or 0. The latest one is at the end.
    undo: Vec<(u32, Undo)>,
    /// Whether the latest one can still be taken back without its number. That goes once, as it does in the Finder.
    fresh: bool,
    /// The number of what is done next.
    name: u32,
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
    /// The path of a second search, for what a sentence means. Every account is asked for it after the words themselves.
    further: Option<String>,
    /// What the latest search asks for, as the person typed it.
    sought: String,
    counted: (i64, u64),
    blocked: Vec<(String, u32)>,
    quiet: Vec<(String, u32)>,
    old: Old,
    /// When the last round was.
    seen: i64,
    /// Mails of the person that the disk refused.
    unwritten: Vec<(Paper, Option<i64>)>,
    files: files::Files,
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
/// The same where the service says by itself when mail comes. Then it is about what other devices do in other folders.
const FOLDERS: i64 = 60_000;
const FOLDERS_BACK: i64 = 300_000;
/// A key that was refused so often, with this pause between, is no good any more.
const REFUSALS: u32 = 3;
const REFUSED: i64 = 20_000;
/// Mail that came so long before the start is news as well. The program starts itself again now and then, and what comes between its last look and the
/// first one after that would be told by nobody. The clock of a Mac may also be ahead.
const JUST_NOW: i64 = 120_000;
const HOUR: i64 = 3_600_000;
/// How often memory goes back to the system while mail comes in.
const TIDY: Duration = Duration::from_secs(30);
/// So many mails of one account a search at Gmail brings here at once. The others come with the rest of the mail.
const MOST_FOUND: usize = 500;
/// Google's advice for one request.
const TOGETHER: usize = 50;
const MARK: &str = "part-of-mail";

/// The colours of accounts, in the order in which new accounts get them. The first ten are easy to tell apart, and their light sisters come after them.
pub const COLORS: [u32; 21] = [
    0x1e88e5, 0xfb8c00, 0x43a047, 0x8e24aa, 0xec407a, 0x00acc1, 0xfdd835, 0xe53935, 0x3949ab, 0x6d4c41, 0x9fa8da, 0xffcc80, 0xc5e1a5, 0xce93d8, 0xf48fb1, 0x80deea,
    0xa1887f, 0xef9a9a, 0xb3e5fc, 0xfff59d, 0xb0bec5,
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
        let mut this = Self { store, words, fed: 0, late: vec![], google, config: None, joining: 0, keys, each: vec![], around, back, online: true, every: FRONT, told: String::new(), undo: vec![], fresh: false, name: 0, waiting: BTreeMap::new(), gone: HashSet::new(), inviting: HashSet::new(), rules: vec![], search: 0, looking: 0, wondered: 0, doing: Doing::default(), untold: true, counted: (0, u64::MAX), blocked: vec![], quiet: vec![], last: 0, seen: 0, unwritten: vec![], old: Old::default(), files: files::Files::default(), further: None, sought: String::new() };
        if this.words.is_new() {
            this.store.feed_all()?;
        }
        let known = this.store.accounts()?;
        this.enter_all(known)?;
        if !this.each.is_empty() && (this.google.is_some() || this.each.iter().any(|own| own.pass.is_some())) {
            this.tell_accounts();
        }
        Ok(this)
    }

    fn enter_all(&mut self, known: Vec<Account>) -> Result<()> {
        for account in known {
            let own = self.own(account);
            if own.key.is_empty() {
                let address = own.account.address.clone();
                (self.around.tell)(Tell::SignIn(address));
            }
        }
        // An address with a key and no account, for when the folder with the mail was thrown away.
        for (address, key) in self.keys.clone() {
            self.account(&address, &Pass::read(&key).map_or_else(String::new, |pass| pass.service.name))?;
        }
        Ok(())
    }

    fn own(&mut self, account: Account) -> &mut Own {
        let key = self.keys.get(&account.address).cloned().unwrap_or_default();
        let mut sync = if account.service.is_empty() { Sync::new(account.id) } else { Sync::direct(account.id) };
        sync.every = self.every;
        let pass = Pass::read(&key);
        let word = pass.as_ref().map(|pass| pass.word.clone()).filter(|word| !word.is_empty());
        let id = account.id;
        self.each.push(Own { account, sync, key, token: String::new(), ends: 0, asking: false, next: 0, since: 0, troubles: 0, faced: false, pass, office: None, refused: (0, 0) });
        if let Some(word) = word {
            self.enter(id, Secret::Word(word), i64::MAX);
        }
        self.each.last_mut().expect("just added")
    }

    /// Asks Google for the photo of the person who has this account.
    fn face(&self, account: u16) {
        if let (Some(google), Some(own)) = (&self.google, self.each.iter().find(|own| own.account.id == account)) {
            let (address, back) = (own.account.address.clone(), self.back.clone());
            (self.around.send)(google.face(&own.token), Box::new(move |reply| drop(back.send(Event::Face(address, reply)))));
        }
    }

    /// Tells Google that Mailwoot no longer needs these accounts, by address and key, and gives the addresses where that did not work.
    fn end(&self, all: Vec<(String, String)>, give: GiveLeft) {
        /// The last answer lets go of it, and that is when everything is known.
        struct Left(Mutex<Vec<String>>, Mutex<Option<GiveLeft>>);
        impl Drop for Left {
            fn drop(&mut self) {
                if let (Ok(left), Ok(Some(give))) = (self.0.get_mut(), self.1.get_mut().map(Option::take)) {
                    give(std::mem::take(left));
                }
            }
        }
        let left = Arc::new(Left(Mutex::new(all.iter().map(|(address, _)| address.clone()).collect()), Mutex::new(Some(give))));
        let Some(google) = self.google.as_ref().filter(|_| self.online) else { return };
        for (address, key) in all {
            let left = left.clone();
            (self.around.send)(google.end(&key), Box::new(move |reply| {
                // A key that Google does not know lets nobody in either.
                let is_ended = matches!(&reply, Reply::Answer(200, _)) || matches!(&reply, Reply::Answer(400, body) if String::from_utf8_lossy(body).contains("invalid_token"));
                if is_ended && let Ok(mut left) = left.0.lock() {
                    left.retain(|one| *one != address);
                }
            }));
        }
    }

    fn books(&self, account: u16) -> PathBuf {
        self.around.dir.join(format!("folders-{account}.db"))
    }

    fn drop_books(&self, account: u16) {
        for end in ["", "-wal", "-shm"] {
            let mut file = self.books(account).into_os_string();
            file.push(end);
            let _ = std::fs::remove_file(file);
        }
    }

    fn config(&mut self) -> Arc<ClientConfig> {
        let trust = self.around.trust;
        self.config.get_or_insert_with(|| wire::config(Box::new(trust))).clone()
    }

    /// Goes on with this key at the service of the account, until it ends.
    fn enter(&mut self, account: u16, secret: Secret, ends: i64) {
        let (file, config, back, asks) = (self.books(account), self.config(), self.back.clone(), self.back.clone());
        let Some(own) = self.each.iter_mut().find(|own| own.account.id == account) else { return };
        let Some(pass) = &own.pass else { return };
        (own.ends, own.next) = (ends, 0);
        if let Some(office) = &own.office {
            return office.secret(secret);
        }
        match Office::open(&file, pass.service.clone(), secret, config, Box::new(move || drop(back.send(Event::Stirred(account)))), Box::new(move |request, done| drop(asks.send(Event::Ask(request, done))))) {
            Ok(office) => own.office = Some(office),
            Err(trouble) => {
                own.next = now() + 60_000;
                own.ends = 0;
                let trouble = format!("The mail of {} cannot be kept on this Mac: {trouble}", own.account.address);
                self.trouble(trouble);
            }
        }
    }

    /// Looks for the way into the mail of an address on a thread of its own, because servers can take their time.
    fn join(&mut self, address: String, look: impl FnOnce(&Arc<ClientConfig>, &dyn Fn(&[String]) -> Vec<Reply>) -> std::result::Result<Pass, WhyNot> + Send + 'static, token: Option<(String, i64)>) {
        self.joining += 1;
        let (number, config, back) = (self.joining, self.config(), self.back.clone());
        let work = move || {
            let fetch = |urls: &[String]| {
                let (send, got) = channel();
                for (n, url) in urls.iter().enumerate() {
                    let send = send.clone();
                    let _ = back.send(Event::Fetch(url.clone(), Box::new(move |reply| drop(send.send((n, reply))))));
                }
                drop(send);
                let (mut all, end) = (vec![Reply::Unsent; urls.len()], Instant::now() + Duration::from_secs(8));
                while let Ok((n, reply)) = got.recv_timeout(end.saturating_duration_since(Instant::now())) {
                    all[n] = reply;
                }
                all
            };
            let found = look(&config, &fetch);
            let _ = back.send(Event::Joined(number, address, found, token));
        };
        if std::thread::Builder::new().name("find servers".into()).spawn(work).is_err() {
            self.trouble("This Mac has no room for one more task. Close some apps and try again.".into());
        }
    }

    /// Whether this address is here with another service than this one, whose name is given then.
    fn is_elsewhere(&self, address: &str, service: &str) -> Option<String> {
        let own = self.each.iter().find(|own| own.account.address.eq_ignore_ascii_case(address))?;
        (own.account.service.is_empty() != service.is_empty()).then(|| own.account.service().to_string())
    }

    /// An address as the account that is here writes it. Large and small letters do not make another mailbox.
    fn as_here(&self, address: &str) -> String {
        self.each.iter().map(|own| &own.account.address).find(|own| own.eq_ignore_ascii_case(address)).map_or_else(|| address.into(), Clone::clone)
    }

    /// The account of an address, which is a new one if need be. `service` is empty for Gmail.
    fn account(&mut self, address: &str, service: &str) -> Result<&mut Own> {
        if let Some(n) = self.each.iter().position(|own| own.account.address == address) {
            return Ok(&mut self.each[n]);
        }
        let id = self.each.iter().map(|own| own.account.id).max().unwrap_or(0).max(self.last) + 1;
        let account = Account { id, name: address.into(), address: address.into(), color: COLORS[self.each.len() % COLORS.len()], service: service.into() };
        // What an earlier account with this number knew of its folders is not true for this one.
        self.drop_books(id);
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

    /// Writes what the disk refused. What the person did after that comes next, before anything is sent.
    pub fn again(&mut self, events: &Receiver<Event>, now: i64) -> Result<()> {
        if !self.unwritten.is_empty() {
            while let Some((paper, after)) = self.unwritten.pop() {
                self.take(Event::Write(paper, after), now)?;
            }
            for event in events.try_iter() {
                self.take(event, now)?;
            }
        }
        Ok(())
    }

    fn work(&mut self, events: &Receiver<Event>) -> Result<()> {
        self.again(events, now())?;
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
                if self.words.is_unclean() {
                    self.clean_words()?;
                }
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
        if now + 60_000 < std::mem::replace(&mut self.seen, now) {
            // The clock was ahead and is set right. No turn waits for the time that it showed.
            self.poke();
            self.old.next = 0;
        }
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
        if !self.online {
            return Ok(wake);
        }
        let (mut questions, mut shut) = (vec![], vec![]);
        for own in self.each.iter_mut().filter(|own| !own.asking && !own.key.is_empty()) {
            if own.since == 0 {
                own.since = now - JUST_NOW;
            }
            if own.next <= now && own.office.is_none() && let Some(pass) = own.pass.as_ref().filter(|pass| !pass.word.is_empty()) {
                shut.push((own.account.id, Secret::Word(pass.word.clone())));
                continue;
            }
            if own.next <= now && own.ends <= now + 60_000 {
                let request = match &own.pass {
                    Some(pass) => self.around.microsoft.as_ref().map(|microsoft| microsoft.refresh(if pass.service.graph.is_empty() { Way::Imap } else { Way::Graph }, &pass.key)),
                    None => self.google.as_ref().map(|google| google.refresh(&own.key)),
                };
                let Some(request) = request else { continue };
                own.asking = true;
                let (id, back) = (own.account.id, self.back.clone());
                (self.around.send)(request, Box::new(move |reply| drop(back.send(Event::Token(id, reply)))));
                continue;
            }
            if own.next <= now && let Some(office) = &own.office {
                // One small question over HTTP tells what is new at Microsoft, as it does at Gmail.
                let is_quick = own.pass.as_ref().is_some_and(|pass| !pass.service.graph.is_empty());
                own.sync.every = if is_quick { self.every } else if !office.sleeps() || self.every == FRONT { FOLDERS } else { FOLDERS_BACK };
                while let Some(call) = own.sync.next(&mut self.store, now)? {
                    let (id, number, back) = (own.account.id, call.number, self.back.clone());
                    office.call(call, false, Box::new(move |reply| drop(back.send(Event::Answer(id, number, reply)))));
                }
                own.next = own.sync.until(now);
            }
            if own.next <= now && let Some(google) = &self.google {
                while let Some(call) = own.sync.next(&mut self.store, now)? {
                    if call.path.starts_with("history?") || call.path == "profile" {
                        questions.push((own.account.id, call.number, call.path, own.token.clone()));
                        continue;
                    }
                    let (id, back) = (own.account.id, self.back.clone());
                    let Call { number, method, path, body, raw } = call;
                    let (api, token, body) = (&google.api_uri, own.token.clone(), body.map(String::into_bytes));
                    let request = match raw {
                        None => Request { method, url: format!("{api}/gmail/v1/users/me/{path}"), token, kind: "application/json", body, more: vec![] },
                        // Mails go up as they are, which allows large ones and saves a quarter of the bytes.
                        Some(raw) => Request {
                            method, url: format!("{api}/upload/gmail/v1/users/me/{path}{}uploadType=multipart", if path.contains('?') { '&' } else { '?' }), token, kind: "multipart/related; boundary=part-of-mail",
                            body: Some([
                                format!("--{MARK}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n").as_bytes(), &body.unwrap_or_default(),
                                format!("\r\n--{MARK}\r\nContent-Type: message/rfc822\r\n\r\n").as_bytes(), &raw, format!("\r\n--{MARK}--\r\n").as_bytes(),
                            ].concat()),
                            more: vec![],
                        },
                    };
                    (self.around.send)(request, Box::new(move |reply| drop(back.send(Event::Answer(id, number, reply)))));
                }
                own.next = own.sync.until(now);
            }
            wake = wake.min(own.next);
        }
        for (id, secret) in shut {
            self.enter(id, secret, i64::MAX);
            wake = now;
        }
        let google = self.google.as_ref();
        for (some, google) in questions.chunks(TOGETHER).filter_map(|some| Some((some, google?))) {
            let (calls, back) = (some.iter().map(|(id, number, ..)| (*id, *number)).collect(), self.back.clone());
            let mut body = String::new();
            for (n, (_, _, path, token)) in some.iter().enumerate() {
                let _ = write!(body, "--{MARK}\r\nContent-Type: application/http\r\nContent-ID: <{n}>\r\n\r\nGET /gmail/v1/users/me/{path} HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n\r\n");
            }
            let _ = write!(body, "--{MARK}--\r\n");
            let request = Request {
                method: Method::Post, url: format!("{}/batch/gmail/v1", google.api_uri), token: String::new(), kind: "multipart/mixed; boundary=part-of-mail", body: Some(body.into_bytes()), more: vec![],
            };
            (self.around.send)(request, Box::new(move |reply| drop(back.send(Event::Answers(calls, reply)))));
        }
        Ok(wake.min(self.read_files(now)?))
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
                    Reply::Answer(200, body) if let Ok(token) = serde_json::from_slice::<Token>(body) && let Some(pass) = &mut own.pass => {
                        own.troubles = 0;
                        // Microsoft gives a new key now and then, and the old one ends some day.
                        if !token.refresh_token.is_empty() && token.refresh_token != pass.key {
                            pass.key.clone_from(&token.refresh_token);
                            own.key = pass.text();
                            let (address, key) = (own.account.address.clone(), own.key.clone());
                            self.keep(&address, key);
                        }
                        self.enter(id, Secret::Token(token.access_token), now + token.expires_in * 1000);
                    }
                    Reply::Answer(200, body) if let Ok(token) = serde_json::from_slice::<Token>(body) => {
                        let has_face = token.has_face() && !std::mem::replace(&mut own.faced, true);
                        (own.token, own.ends, own.next, own.troubles) = (token.access_token, now + token.expires_in * 1000, 0, 0);
                        if has_face {
                            self.face(id);
                        } else if !std::mem::replace(&mut own.faced, true) {
                            (self.around.tell)(Tell::Face(own.account.address.clone(), String::new()));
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
                    let request = Request { method: Method::Get, url: format!("{api}/gmail/v1/users/me/profile"), token: token.access_token.clone(), kind: "", body: None, more: vec![] };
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
                if let Some(service) = self.is_elsewhere(&address, "") {
                    let (title, text) = WhyNot::Here(service).words(&address);
                    self.not_signed_in(&format!("{title}. {text}"));
                    return Ok(());
                }
                let address = self.as_here(&address);
                self.keep(&address, token.refresh_token.clone());
                let has_face = token.has_face();
                let own = self.account(&address, "")?;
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
            Event::Join(address, word, by_hand) => {
                let address = address.trim().to_string();
                if !self.online {
                    (self.around.tell)(Tell::NotJoined(address, WhyNot::Away));
                    return Ok(());
                }
                let whose = address.clone();
                // An account that is here has its servers already. They are looked for anew when they do not answer.
                let known = self.each.iter().find(|own| own.account.address.eq_ignore_ascii_case(&address)).and_then(|own| own.pass.as_ref()).map(|pass| pass.service.clone());
                self.join(address, move |config, fetch| {
                    let again = known.filter(|service| by_hand.is_none() && !service.keeps).map(|service| find::join(&whose, &word, Some(service), config, fetch));
                    let (service, word) = match again {
                        None | Some(Err(WhyNot::Away | WhyNot::Unproven(_))) => find::join(&whose, &word, by_hand, config, fetch),
                        Some(found) => found,
                    }?;
                    Ok(Pass { service, word, key: String::new() })
                }, None);
            }
            Event::Admit(microsoft, way, code) => {
                let back = self.back.clone();
                (self.around.send)(microsoft.exchange(way, &code), Box::new(move |reply| drop(back.send(Event::Admitted(way, reply)))));
                self.around.microsoft = Some(microsoft);
            }
            Event::Admitted(way, reply) => match &reply {
                Reply::Answer(200, body) if let Some(token) = serde_json::from_slice::<Token>(body).ok().filter(|token| microsoft::is_enough(way, token)) && let Some(address) = microsoft::address(&token) => {
                    let (whose, access, personal) = (address.clone(), token.access_token.clone(), microsoft::is_personal(&token));
                    let (key, ends) = (token.refresh_token, now + token.expires_in * 1000);
                    if way == Way::Graph {
                        self.joining += 1;
                        let (number, back, api) = (self.joining, self.back.clone(), self.around.microsoft.as_ref().map_or_else(String::new, |microsoft| microsoft.api.clone()));
                        let service = Service { name: MICROSOFT.into(), user: whose, keeps: true, graph: api.clone(), ..Service::default() };
                        // Whoever can sign in at Microsoft need not have a mailbox there.
                        let request = Request { method: Method::Get, url: format!("{api}/me/mailFolders/inbox?$select=id"), token: access, kind: "", body: None, more: vec![] };
                        (self.around.send)(request, Box::new(move |reply| {
                            let found = match &reply {
                                Reply::Answer(200, _) => Ok(Pass { service, word: String::new(), key }),
                                Reply::Answer(400..=428 | 430..=499, body) => Err(WhyNot::Homeless(why(body))),
                                _ => Err(WhyNot::Away),
                            };
                            let _ = back.send(Event::Joined(number, address, found, Some((token.access_token, ends))));
                        }));
                        return Ok(());
                    }
                    self.join(address, move |config, _| find::join_microsoft(&whose, &access, personal, config).map(|service| Pass { service, word: String::new(), key }), Some((token.access_token, ends)));
                }
                Reply::Answer(200, _) => self.not_signed_in("Microsoft did not let Mailwoot read and send the mail of this account. Please try again and accept what its page asks."),
                Reply::Unsent | Reply::Lost => self.not_signed_in("Microsoft could not be reached. Look at the internet connection of this Mac and try again."),
                Reply::Answer(..) => self.not_signed_in("Microsoft did not finish signing in. Please try again."),
            },
            Event::Unjoin => self.joining += 1,
            Event::Unlocked(keys) => {
                // Whoever has signed in meanwhile has the newer key.
                keys.into_iter().for_each(|(address, key)| _ = self.keys.entry(address).or_insert(key));
                let order: Vec<u16> = self.each.iter().map(|own| own.account.id).collect();
                let (open, locked): (Vec<_>, Vec<_>) = std::mem::take(&mut self.each).into_iter().partition(|own| !own.key.is_empty());
                self.each = open;
                self.enter_all(locked.into_iter().map(|own| own.account).collect())?;
                self.each.sort_by_key(|own| order.iter().position(|id| *id == own.account.id).unwrap_or(usize::MAX));
                self.tell_accounts();
            }
            Event::Joined(number, ..) if number != self.joining => {}
            Event::Joined(_, address, found, token) => {
                let name = found.as_ref().map_or("", |pass| &pass.service.name);
                let found = match self.is_elsewhere(&address, name).filter(|_| found.is_ok()) {
                    Some(service) => Err(WhyNot::Here(service)),
                    None => found,
                };
                match found {
                    Ok(pass) => self.joined(&address, pass, token)?,
                    Err(why) => (self.around.tell)(Tell::NotJoined(address, why)),
                }
            }
            Event::Fetch(url, done) => {
                if self.online && url.starts_with("https://") {
                    (self.around.send)(Request { method: Method::Get, url, token: String::new(), kind: "", body: None, more: vec![] }, done);
                } else {
                    done(Reply::Unsent);
                }
            }
            Event::Ask(request, done) => if self.online { (self.around.send)(request, done) } else { done(Reply::Unsent) },
            Event::Stirred(id) => {
                if let Some(own) = self.each.iter_mut().find(|own| own.account.id == id) {
                    own.sync.poke();
                    own.next = 0;
                }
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
                self.each.iter().filter_map(|own| own.office.as_ref()).for_each(|office| office.check(false));
                self.poke();
            }
            Event::Woke => {
                self.each.iter().filter_map(|own| own.office.as_ref()).for_each(|office| office.check(true));
                self.poke();
            }
            Event::Online(online) => {
                self.online = online;
                if online {
                    // Connections of the network before are dead, and nobody says so.
                    self.each.iter().filter_map(|own| own.office.as_ref()).for_each(|office| office.check(true));
                    self.reach_files();
                }
                self.poke();
            }
            Event::Name(name) => self.name = name,
            Event::Act(mails, action) => {
                let (changed, undo) = self.store.act(&mails, action, now)?;
                // Opening a mail must not stand in the way of taking back what was done before it.
                let read = action == Action::Read;
                if !read {
                    self.did(&changed, undo);
                }
                if !read || !changed.is_empty() {
                    self.acted(changed, read);
                }
            }
            Event::Reached(then) => then(),
            Event::Undo | Event::TakeBack(_) => {
                let which = match event {
                    Event::TakeBack(name) => self.undo.iter().position(|one| one.0 == name),
                    _ => self.undo.len().checked_sub(1).filter(|_| self.fresh),
                };
                if let Some(n) = which {
                    let (_, undo) = self.undo.remove(n);
                    self.fresh &= n < self.undo.len();
                    let (changed, late) = self.store.undo(&undo, now)?;
                    self.acted(changed, false);
                    if late {
                        self.trouble("The draft has been deleted and cannot be brought back any more.".into());
                    }
                }
            }
            Event::Write(paper, after) => {
                let Paper { account, marker, raw, thread, old, from, remind } = paper;
                if !self.each.iter().any(|own| own.account.id == account) {
                    let why = NO_ACCOUNT.to_string();
                    (self.around.tell)(if after.is_some() { Tell::Unsent(marker, why) } else { Tell::Unkept(marker, why) });
                    return Ok(());
                }
                let late = self.gone.contains(&(account, marker.clone()));
                let written = if late { Ok(None) } else { self.store.write(&Written { account, raw: &raw, marker: &marker, thread, old, remind }, after) };
                let written = match written {
                    Ok(id) => id,
                    Err(trouble) => {
                        // Its window may be closed by now, so this is the only place that still has it.
                        self.unwritten.retain(|(paper, _)| (paper.account, &paper.marker) != (account, &marker));
                        self.unwritten.push((Paper { account, marker, raw, thread, old, from, remind }, after));
                        return Err(trouble.into());
                    }
                };
                match written {
                    Some(id) => {
                        let changed = self.store.show(id, from, now)?;
                        if !changed.is_empty() {
                            self.feed()?;
                            self.acted(changed, false);
                        }
                    }
                    None => (self.around.tell)(Tell::Late(marker)),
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
            Event::Away(account, marker, draft) => {
                let changed = self.store.throw_away(account, &marker, draft, now)?;
                self.gone.insert((account, marker));
                self.acted(changed, false);
                self.hurry(Some(account));
            }
            Event::Keep(account, marker) => {
                self.gone.remove(&(account, marker.clone()));
                let changed = self.store.keep(account, &marker, now)?;
                self.acted(changed, false);
            }
            Event::Whole(mail, give) => {
                // What was written here is here, and Gmail may not have it yet.
                if let Some(raw) = self.store.written(mail)? {
                    let text = crate::message::as_gmail(&raw, 0, 0, now);
                    give(serde_json::from_str(&text).ok().as_ref());
                    return Ok(());
                }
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
            // Whoever opens a file may look for it later, also when the mail is old.
            Event::Bytes(mail, at, give) => if let Some(bytes) = self.store.written(mail)?.and_then(|raw| crate::mime::read(&raw).find(&at)?.body.clone()) {
                give(Some(bytes));
            } else { match self.store.open_files(mail).and_then(|()| self.store.gmail(mail)) {
                Ok((account, gmail)) => self.get(account, &format!("messages/{gmail:x}/attachments/{at}"), Box::new(move |reply| {
                    give(if let Reply::Answer(200, body) = &reply { attached(body) } else { None });
                })),
                Err(_) => give(None),
            } }
            Event::Listed(mail, reply) => self.listed(mail, &reply, now)?,
            Event::Brought(mail, reply) => self.brought_file(mail, &reply, now)?,
            Event::Read(mail, words) => self.file_says(mail, words, now)?,
            Event::Dear(dear) => self.files.dear = dear,
            Event::Raw(mail, give) => if let Some(raw) = self.store.written(mail)? { give(Some(raw)) } else { match self.store.gmail(mail) {
                Ok((account, gmail)) => self.get(account, &format!("messages/{gmail:x}?format=raw"), Box::new(move |reply| {
                    give(if let Reply::Answer(200, body) = &reply { crate::message::raw(body) } else { None });
                })),
                Err(_) => give(None),
            } },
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
                self.call(account, method, &path, body, true, Box::new(move |reply| drop(back.send(Event::Labelled(account, reply)))));
            }
            Event::Labelled(account, reply) => {
                let service = self.each.iter().find(|own| own.account.id == account).map_or("Gmail", |own| own.account.service()).to_string();
                match &reply {
                    Reply::Answer(200..300, _) => {}
                    Reply::Answer(_, body) => (self.around.tell)(Tell::Trouble(format!("{service} did not change the label. {}", why(body)))),
                    _ => (self.around.tell)(Tell::Trouble(format!("The label could not be changed, because {service} did not answer. Please try again when the Mac is online."))),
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
                let (changed, undo) = self.carry_out(&mails, &rule, now)?;
                self.did(&changed, undo);
                if !changed.is_empty() {
                    self.acted(changed, false);
                }
            }
            Event::Forget(id) => {
                let Some(n) = self.each.iter().position(|own| own.account.id == id) else { return Ok(()) };
                let (address, service) = (self.each[n].account.address.clone(), self.each[n].account.service().to_string());
                let google = self.each[n].at_google();
                // Noted before, so that a stop at any moment after it cannot leave the words of its mail here for good.
                let _ = self.words.soil();
                match self.store.forget(id)? {
                    None => (self.around.tell)(Tell::Trouble(format!("{address} was not removed, because a mail written there has not reached {service} yet. Look among its drafts, and try again when it is there."))),
                    Some(gone) => {
                        self.each.remove(n);
                        self.drop_books(id);
                        // An answer to the old account that is still on its way must not reach a new one.
                        self.last = self.last.max(id);
                        self.undo.clear();
                        // Only a key that is named can be taken out, because `keep` leaves alone what it does not hear of.
                        self.keys.insert(address.clone(), String::new());
                        if !(self.around.keep)(&self.keys) {
                            let place = if service == "Gmail" { "at myaccount.google.com/connections".into() } else { format!("in the settings of {service}") };
                            self.trouble(format!("macOS did not let Mailwoot take the sign-in of {address} out of the Keychain. To end it, take away the access {place}."));
                        }
                        self.keys.remove(&address);
                        (self.around.tell)(Tell::News(News { gone, ..News::default() }));
                        self.tell_accounts();
                        if let Some(own) = google {
                            let back = self.back.clone();
                            self.end(vec![own], Box::new(move |left| if !left.is_empty() { drop(back.send(Event::StillOpen(left))) }));
                        }
                        self.clean_words()?;
                    }
                }
            }
            Event::StillOpen(left) => (self.around.tell)(Tell::Trouble(still_open(&left))),
            Event::ForgetAll(give) => {
                let all = self.each.iter().filter_map(Own::at_google).collect();
                // From here on nobody asks Google for anything, or each account would want to be signed in again.
                self.each.clear();
                self.end(all, give);
            }
            Event::Settled(give) => give(self.unwritten.is_empty() && self.store.is_settled()?),
            Event::Leave(url, give) => {
                if !self.online || !url.starts_with("https://") {
                    give(Reply::Unsent);
                    return Ok(());
                }
                let request = Request { method: Method::Post, url, token: String::new(), kind: "application/x-www-form-urlencoded", body: Some(b"List-Unsubscribe=One-Click".to_vec()), more: vec![] };
                (self.around.send)(request, give);
            }
            Event::Search(text, account) => {
                (self.search, self.looking) = (self.search + 1, 0);
                self.sought.clone_from(&text);
                // Told in any case, because whoever asked takes it for going on until then.
                self.untold = true;
                self.store.calm()?;
                if !text.is_empty() {
                    let path = |q: &str| format!("messages?maxResults=100&{}", form(&[("q", q)]));
                    let context = Context { now: when::now(), offset: &when::offset, account, place: &|_| None };
                    self.further = query::asked(&text, self.store.next()? as usize, &self.words, &context).map(|asked| path(&asked.written()));
                    let path = path(&text);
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
                let means = self.further.as_ref().is_some_and(|further| path.starts_with(further));
                if !mails.is_empty() {
                    (self.around.tell)(Tell::Fits { text: self.sought.clone(), account, mails, means });
                }
                if let Some(page) = found.next_page_token.filter(|_| before < MOST_FOUND) {
                    let path = path.split("&pageToken").next().unwrap_or_default();
                    self.look(account, before, format!("{path}&pageToken={page}"));
                } else if let Some(further) = self.further.clone().filter(|further| before < MOST_FOUND && !path.starts_with(further)) {
                    self.look(account, before, further);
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
        self.call(account, Method::Get, path, None, true, done);
    }

    /// The same for what nobody waits for.
    fn get_later(&self, account: u16, path: &str, done: Done) {
        self.call(account, Method::Get, path, None, false, done);
    }

    fn call(&self, account: u16, method: Method, path: &str, body: Option<Vec<u8>>, soon: bool, done: Done) {
        let own = self.each.iter().find(|own| own.account.id == account);
        if let Some(office) = own.and_then(|own| own.office.as_ref()).filter(|_| self.online) {
            let body = body.map(|body| String::from_utf8_lossy(&body).into_owned());
            return office.call(Call { number: 0, method, path: path.into(), body, raw: None }, soon, done);
        }
        let own = own.filter(|own| !own.token.is_empty());
        let (Some(google), Some(own)) = (self.google.as_ref().filter(|_| self.online), own) else { return done(Reply::Unsent) };
        let url = format!("{}/gmail/v1/users/me/{path}", google.api_uri);
        (self.around.send)(Request { method, url, token: own.token.clone(), kind: if body.is_some() { "application/json" } else { "" }, body, more: vec![] }, done);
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
        let is_refused = matches!(reply, Reply::Answer(401, _));
        own.next = 0;
        if !is_refused {
            own.refused.0 = 0;
        } else if own.pass.is_none() {
            own.ends = 0;
        } else if now >= own.refused.1 {
            // Calls that waited together are refused together, and count as one.
            own.refused = (own.refused.0 + 1, now + REFUSED);
            if own.office.is_some() && own.pass.as_ref().is_some_and(|pass| pass.word.is_empty()) {
                own.ends = 0;
            }
        }
        if own.refused.0 >= REFUSALS && !own.key.is_empty() {
            own.key.clear();
            (self.around.tell)(Tell::SignIn(own.account.address.clone()));
        }
        own.sync.answer(&mut self.store, number, reply, now)?;
        let mut news = std::mem::take(&mut own.sync.news);
        self.late.extend(&news.filled);
        let since = own.since;
        // What an account sends to itself, as a server or a printer does with the address of its owner, counts too: Gmail has it in the Inbox and in Sent.
        let is_news = |mail: &Mail| mail.flags & (INBOX | UNREAD) == INBOX | UNREAD && i64::from(mail.date) * 1000 >= since;
        for (whose, action, need) in [(&self.blocked, Action::Trash, INBOX), (&self.quiet, Action::Read, LIST | UNREAD)] {
            let theirs: Vec<u32> = news.changed.iter().filter(|mail| mail.flags & need == need && news.new.contains(&mail.id) && self.is_from(whose, mail)).map(|mail| mail.id).collect();
            if !theirs.is_empty() {
                for mail in self.store.act(&theirs, action, now)?.0 {
                    news.changed.retain(|one| one.id != mail.id);
                    news.changed.push(mail);
                }
            }
        }
        let (address, service) = self.each.iter().find(|own| own.account.id == id).map(|own| (own.account.address.clone(), own.account.service().to_string())).unwrap_or_default();
        // The clocks of this Mac and of Gmail may differ by some minutes. Mail that was here before is never among these.
        let ours = |rule: &Rule, mail: &Mail| mail.date.saturating_add(300) >= rule.since && mail.flags & (SENT | DRAFT | SPAM | TRASH | GONE) == 0 && news.new.contains(&mail.id);
        let rules: Vec<(Rule, Vec<u32>)> = self.rules.iter().filter(|rule| rule.account.is_empty() || rule.account.eq_ignore_ascii_case(&address))
            .map(|rule| (rule.clone(), news.changed.iter().filter(|mail| ours(rule, mail)).map(|mail| mail.id).collect())).filter(|(_, mails): &(_, Vec<u32>)| !mails.is_empty()).collect();
        if !rules.is_empty() {
            self.feed()?;
        }
        for (rule, mails) in rules {
            let fits = rule.fits(&self.words, &mails, &|mail, body| self.store.read(mail, body).unwrap_or_default());
            for mail in self.carry_out(&fits, &rule, now)?.0 {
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
                Post::Unkept(marker, answer) => Tell::Unkept(marker, why(answer.as_bytes())),
            });
        }
        if news.told.iter().any(|told| told.label != "UNREAD") {
            self.trouble(format!("{service} did not accept a change. The list shows the mail as it is at {service}."));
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

    /// Notes how to take back what was just done. What changed nothing cannot be taken back, and its number is used up.
    fn did(&mut self, changed: &[Mail], undo: Undo) {
        const KEPT: usize = 20;
        let name = std::mem::take(&mut self.name);
        if changed.is_empty() {
            return;
        }
        if self.undo.len() == KEPT {
            self.undo.remove(0);
        }
        self.undo.push((name, undo));
        self.fresh = true;
    }

    /// Does with these mails what a rule says. The last state of each stands last.
    fn carry_out(&mut self, mails: &[u32], rule: &Rule, now: i64) -> Result<(Vec<Mail>, Undo)> {
        let (mut changed, mut undo) = (vec![], Undo::default());
        for action in &rule.actions {
            let (more, back) = self.store.act(mails, *action, now)?;
            changed.extend(more);
            undo = undo.after(back);
        }
        if !rule.label.is_empty() {
            for own in &self.each {
                let label = self.store.labels(own.account.id)?.into_iter().find(|label| label.2.eq_ignore_ascii_case(&rule.label));
                let theirs: Vec<u32> = mails.iter().copied().filter(|mail| self.store.mail(*mail).is_ok_and(|mail| mail.account == own.account.id)).collect();
                if let Some((label, ..)) = label.filter(|_| !theirs.is_empty()) {
                    let (more, back) = self.store.act(&theirs, Action::Label(label), now)?;
                    changed.extend(more);
                    undo = undo.after(back);
                }
            }
        }
        Ok((changed, undo))
    }

    /// Takes the words of mails that are gone out of the word index, while nobody waits for it.
    fn clean_words(&mut self) -> Result<()> {
        self.store.fed(&self.words.flush()?)?;
        let (words, (here, next)) = (self.words.clone(), self.store.known()?);
        let work = move || {
            haste(Haste::Later);
            // Where the disk is full, the note stays and the next round of the day does it.
            let _ = words.clean(&here, next);
        };
        let _ = std::thread::Builder::new().name("clean words".into()).spawn(work);
        Ok(())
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

    /// An address with a password, or at Microsoft, has shown that it works.
    fn joined(&mut self, address: &str, pass: Pass, token: Option<(String, i64)>) -> Result<()> {
        let address = &*self.as_here(address);
        self.keep(address, pass.text());
        let own = self.account(address, &pass.service.name)?;
        let id = own.account.id;
        // The same mailbox over another way.
        if own.account.service != pass.service.name {
            own.account.service.clone_from(&pass.service.name);
            self.store.set_service(id, &pass.service.name)?;
            self.tell_accounts();
        }
        let Some(own) = self.each.iter_mut().find(|own| own.account.id == id) else { return Ok(()) };
        if own.pass.as_ref().is_some_and(|had| had.service != pass.service) {
            // Whatever still waits there is asked anew at the other one, which numbers its mails in its own way.
            own.office = None;
            own.sync.again();
            self.drop_books(id);
        }
        let Some(own) = self.each.iter_mut().find(|own| own.account.id == id) else { return Ok(()) };
        (own.key, own.refused, own.troubles) = (pass.text(), (0, 0), 0);
        own.sync.poke();
        let (secret, ends) = token.map_or_else(|| (Secret::Word(pass.word.clone()), i64::MAX), |(token, ends)| (Secret::Token(token), ends));
        own.pass = Some(pass);
        self.enter(id, secret, ends);
        self.counted = (1, u64::MAX);
        (self.around.tell)(Tell::SignedIn(address.into()));
        Ok(())
    }

    /// Puts the key of this address into the safe place.
    fn keep(&mut self, address: &str, key: String) {
        self.keys.insert(address.into(), key);
        if !(self.around.keep)(&self.keys) {
            self.trouble(format!("macOS did not keep the sign-in of {address}. Everything works now, but after the next start Mailwoot asks you to sign in again."));
        }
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

pub(crate) fn why(body: &[u8]) -> String {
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
