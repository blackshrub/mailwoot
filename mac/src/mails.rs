//! The window's side of the engine. Lists and searches are worked out on a thread of their own, so typing and scrolling never wait for
//! them. The texts of the few mails on the screen are read directly, which takes a tenth of a millisecond.
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use dispatch2::DispatchQueue;
use engine::changes::Action;
use engine::cited::Cited;
use engine::code;
use engine::doubt::{Doubt, Known, Names};
use engine::first;
use engine::google::{Code, Door, Google};
use engine::imap::find::{MICROSOFT, Why as WhyNot};
use engine::microsoft::{Microsoft, Way, is_company};
use engine::heights::{Heights, LINED, PLAIN, Sizes};
use engine::index::{BACK, DRAFT, GONE, INBOX, Mail, PINNED, Row, SENT, SPAM, TRASH, UNREAD, place_of};
use engine::leave::{self, Leave, Stage};
use engine::line::{Line, line};
use engine::logo::{Logos, Print};
use engine::names::{picture, shown};
use engine::compose::{self, Origin};
use engine::message::{Begun, unpacked};
use engine::outbox::Unsent;
use engine::invite::{self, Guest, Invite, Said, Wants};
use engine::people::{People, addresses, groups};
use engine::place::{Folder, first as put_first};
use engine::query::{self, Context, Hits, Sure, search};
use engine::store::{Account, Head, PATIENCE, Store};
use engine::{Haste, haste, text, when};
use engine::words::Words;
use engine::bring::Brought;
use engine::worker::{Around, Doing, Event, Tell, Worker};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};

use crate::crowd::Crowd;
use crate::{net, quiet, settings};

/// Where the person is: a folder of one account or of all of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub account: Option<u16>,
    pub folder: Folder,
}

/// Everything in the Inboxes of all accounts, which is where the window starts.
pub const START: Place = Place { account: None, folder: Folder::Inbox };

impl Default for Place {
    fn default() -> Self {
        START
    }
}

pub enum Ask {
    /// The conversations of a place, or those that fit the text.
    List { number: u64, place: Place, text: String },
    /// The numbers in the sidebar.
    Counts,
    /// From now on it matters who writes through a list, until nothing comes with this. It names who was asked to stop, by which account and when,
    /// and whom the person trusts.
    Senders(Option<(Vec<(String, u16, u32)>, Vec<String>)>),
    /// The single mails that fit this search in one account or in all, for whoever wants to know it.
    Fits(String, Option<u16>, Box<dyn FnOnce(Vec<u32>) + Send>),
    /// Which files have these words, in the conversations of these mails.
    Cited(Vec<String>, Vec<u32>),
    /// Everything unread in a place was read.
    Read(Place),
    /// The program is up. Before that nothing may take time from it.
    Gmail,
    /// From the thread that keeps the accounts the same as Gmail.
    Tell(Tell),
}

#[derive(Default)]
pub struct Found {
    pub number: u64,
    pub place: Place,
    pub rows: Arc<Vec<Row>>,
    pub heights: Heights,
    pub marks: Vec<String>,
    /// From this row on the mails do not have the words that were typed, but what they mean, and this is how they were understood.
    pub alike: Option<(usize, String)>,
    /// How long the engine took, in milliseconds.
    pub took: f64,
}

pub enum Answer {
    List(Found),
    /// For these words of a search, the files that have them in the conversation of each of these mails.
    Cited(Vec<String>, Vec<(u32, Vec<Cited>)>),
    Counts(Unread),
    /// Everybody who writes through a list.
    Senders(Vec<engine::store::Sender>),
    Accounts(Vec<Account>),
    /// The person's own labels are others now.
    Labels,
    /// Mails that just came into an Inbox.
    New(Vec<u32>),
    /// The mail with this marker has left, or could not be taken back any more.
    Sent(String),
    /// It had left before the person took it back or changed it.
    Late(String),
    /// It has not, with what Gmail says about it.
    Unsent(String, String),
    Unkept(String, String),
    /// Google wants the person to sign in to this address again.
    SignIn(String),
    SignedIn(String),
    /// Where the photo of the person with this address is, or nothing where Google has not been asked for it.
    Face(String, String),
    /// With the reason, which is empty when the person said no.
    NotSignedIn(String),
    /// The same for this address with a password or at Microsoft.
    NotJoined(String, WhyNot),
    Doing(Doing),
    /// Mail of other programs is here.
    Brought(Brought),
    Trouble(String),
}

/// How many conversations in the Inbox of each account have an unread mail, by the number of the account.
pub type Unread = Vec<u32>;

pub struct Mails {
    pub accounts: RefCell<Vec<Account>>,
    kept_labels: RefCell<HashMap<u16, Vec<(u32, String, String)>>>,
    dir: PathBuf,
    store: Store,
    ask: Sender<Ask>,
    events: Sender<Event>,
    answers: Receiver<Answer>,
    /// Those that came while a list was waited for.
    aside: RefCell<std::collections::VecDeque<Answer>>,
    /// The latest question about a list. Answers to older ones are dropped.
    number: Cell<u64>,
    /// The list shows drafts.
    among_drafts: Cell<bool>,
    /// What the first list looked like when the program last ran.
    first: Cell<Option<(Found, Unread)>>,
    /// When a page of Google was opened in the browser. Only this program can take its answer.
    pub signing_in: Cell<Option<Instant>>,
    /// Whose logo is whose. Read when the first one is looked at.
    logos: RefCell<Option<Logos>>,
    /// Old mails whose text was asked for and is not here.
    fetched: RefCell<HashMap<u32, Missing>>,
}

/// One mail of an open conversation, without its text.
pub struct Letter {
    pub id: u32,
    pub from: String,
    /// Its address, unless that is what `from` says already.
    pub address: String,
    /// Everybody in it.
    pub crowd: Crowd,
    pub time: String,
    /// The same, as short as in the list.
    pub short: String,
    pub letter: String,
    pub disc: (u32, u32),
    /// The address of the sender, and whether nothing is odd about it, so that their logo may stand beside it.
    pub who: (String, bool),
    pub preview: String,
    pub files: Vec<String>,
    pub unread: bool,
    /// Its pictures may be fetched from the internet.
    pub outside: bool,
    /// It came from a list that says how to leave it, and how far that is.
    pub list: Option<Leaving>,
    /// The person has not sent it yet.
    pub draft: bool,
    /// When it leaves by itself, and whether it should have left and does not get any further.
    pub fate: (Option<u32>, bool),
    /// It lets the person in somewhere.
    pub code: Option<String>,
    /// When the person hears that nobody answered it.
    pub waits: Option<String>,
    /// An answer could go to more people than one.
    pub several: bool,
    pub warning: Option<Warning>,
    pub meeting: Option<Meeting>,
    /// Only its first words are here.
    pub missing: Option<Missing>,
}

/// Why the text of an old mail is not here yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Missing {
    Coming,
    Offline,
    Failed,
}

/// What became of the wish to leave a list.
#[derive(Clone, Copy, PartialEq)]
pub enum Leaving {
    No,
    Now,
    /// Only the person can do the rest, on a page of the sender. With `true` it has been opened.
    Page(bool),
    Done,
}

/// A meeting that a mail is about, as its card shows it.
#[derive(Clone, PartialEq)]
pub struct Meeting {
    /// The leaf of the calendar: "Dec" and "26".
    pub month: String,
    pub day: String,
    pub title: String,
    /// When, where, and who wants what.
    pub lines: Vec<String>,
    pub said: Said,
    /// The person can say whether they come.
    pub asks: bool,
    /// It does not take place, or no longer.
    pub off: bool,
}

impl Meeting {
    /// `later` is what mails after this one say about meetings.
    fn new(invite: &Invite, said: Said, mine: &[&str], later: &[Invite], may: bool) -> Self {
        let name = |guest: &Guest| if mine.iter().any(|one| one.eq_ignore_ascii_case(&guest.address)) { "You".into() } else if guest.name.is_empty() { guest.address.clone() } else { guest.name.clone() };
        let (host, now) = (name(&invite.organizer), when::now());
        let newer = later.iter().find(|one| one.is_same(invite) && matches!(one.wants, Wants::Answer | Wants::Cancel));
        let off = invite.wants == Wants::Cancel || newer.is_some_and(|one| one.wants == Wants::Cancel);
        // One that repeats goes on after its first day.
        let over = invite.end < now && invite.repeats.is_empty();
        let others = invite.guests.iter().filter(|guest| guest.address != invite.organizer.address && name(guest) != "You").count();
        let who = match invite.wants {
            _ if off => if invite.wants == Wants::Cancel { format!("{host} canceled this meeting") } else { "This meeting was canceled in a later message".into() },
            Wants::Answer if newer.is_some() => "A later message changes this invitation".into(),
            Wants::Answer | Wants::Nothing if over => "This meeting is over".into(),
            Wants::Answer => match others {
                0 => format!("{host} invites you"),
                1 => format!("{host} invites you and one other person"),
                _ => format!("{host} invites you and {others} others"),
            },
            Wants::Report => invite.guests.first().map(|guest| format!("{} {}", name(guest), match guest.said { Said::Yes => "accepted", Said::Maybe => "may come", Said::No => "declined", Said::Nothing => "has not answered yet" })).unwrap_or_default(),
            _ if invite.organizer.address.is_empty() => String::new(),
            _ => format!("From {host}"),
        };
        let time = if invite.repeats.is_empty() { invite.when() } else { format!("{}. {}", invite.when(), invite.repeats) };
        let (month, day) = when::leaf(invite.start);
        let own = invite.me(mine).map(|guest| guest.said).unwrap_or_default();
        Self {
            month, day, title: if invite.title.is_empty() { "Meeting".into() } else { invite.title.clone() },
            lines: [time, invite.place.clone(), who].into_iter().filter(|line| !line.is_empty()).collect(),
            said: if said == Said::Nothing { own } else { said },
            asks: may && invite.wants == Wants::Answer && newer.is_none() && !over && !off && !mine.iter().any(|one| one.eq_ignore_ascii_case(&invite.organizer.address)),
            off,
        }
    }
}

/// Why the sender may be somebody else than it seems.
#[derive(Clone)]
pub struct Warning {
    pub title: String,
    pub text: String,
    /// It looks made to deceive, so its pictures stay away until they are asked for. Fetching them would tell the sender that somebody reads.
    pub strong: bool,
    /// The person may say that this address is right. Not when the address itself may be borrowed.
    pub excused: bool,
}

impl Warning {
    fn new(doubt: Doubt) -> Self {
        const FAKE: &str = "This may be a fake sender";
        let (strong, excused) = (!matches!(doubt, Doubt::OtherAddress { .. } | Doubt::OtherPlace { .. } | Doubt::Wears { .. } | Doubt::Private { .. } | Doubt::Unproven { .. }), !matches!(doubt, Doubt::Unproven { .. }));
        let (title, text) = match doubt {
            Doubt::Imitates { place, real } => (FAKE.into(), format!("The address ends in {place}. It looks like {real}, but it belongs to somebody else.")),
            Doubt::Mixed { place } => (FAKE.into(), format!("The address ends in {place}. It mixes letters of different alphabets that look the same.")),
            Doubt::SaysOther { said, from } => (FAKE.into(), format!("The name shows {said}, but the message comes from {from}.")),
            Doubt::NotFrom { company, place } => (format!("This is probably not {company}"), format!("The name says {company}, but the address ends in {place}.")),
            Doubt::OtherAddress { name, known, from } => (format!("You know {name} by another address"), format!("You write to {known}. This message comes from {from}.")),
            Doubt::OtherPlace { name, known, place } => (format!("{name} usually writes from another address"), format!("Its messages came from {known} until now. This one comes from {place}. Be careful if you did not expect it.")),
            Doubt::Shows { company, place } => (format!("This is probably not {company}"), format!("The message shows the logo of {company}, but it comes from {place}.")),
            Doubt::Wears { known, place } => (format!("This shows the logo of {known}"), format!("The message comes from {place}, which never wrote to you with this logo. Be careful if you did not expect it.")),
            Doubt::Private { name, place } => ("A company with a private address".into(), format!("Anybody can make an address at {place} and call it {name}. Banks and large companies write from their own.")),
            Doubt::Unproven { place } => ("The sender could not be confirmed".into(), format!("Your mail service could not confirm that this message comes from {place}. Be careful with links and with requests for money.")),
        };
        Self { title, text, strong, excused }
    }
}

impl Letter {
    /// Whether the sender is very likely a false one, so that blocking is what helps.
    pub fn is_doubted(&self) -> bool {
        self.warning.as_ref().is_some_and(|warning| warning.strong)
    }
}

/// Who is who in this person's mail, and when that was read.
static KNOWN: RwLock<Option<(Instant, Arc<Known>)>> = RwLock::new(None);
static KNOWING: AtomicBool = AtomicBool::new(false);

/// Stands for the Inbox among the numbers of the labels.
pub const INBOX_TAG: u32 = u32::MAX;

/// What stands behind the subject of a conversation.
#[derive(Default, PartialEq)]
pub struct Tags {
    pub labels: Vec<(u32, String)>,
    pub important: bool,
}

#[derive(Default)]
pub struct Talk {
    pub subject: String,
    pub tags: Tags,
    /// Oldest first.
    pub mails: Vec<Letter>,
    /// So many more lie in Trash or Spam.
    pub aside: usize,
    /// The newest one comes first.
    pub down: bool,
}

impl Mails {
    /// Opens the mail in `dir` and starts working out the first list at once.
    pub fn open(dir: PathBuf, first: Place) -> Result<Self, Box<dyn Error>> {
        std::fs::create_dir_all(&dir)?;
        let store = Store::open(&dir.join("mail.db"))?;
        let accounts = store.accounts()?;
        let kept = first::read(&dir.join(FIRST)).map(|(rows, unread)| (Found { heights: heights(&rows), rows: rows.into(), ..Found::default() }, unread));
        let (ask, asked) = channel();
        let (answer, answers) = channel();
        ask.send(Ask::List { number: 0, place: first, text: String::new() })?;
        ask.send(Ask::Counts)?;
        let (events, come) = channel();
        let gmail = Gmail { ask: ask.clone(), events: events.clone(), come };
        let folder = dir.clone();
        std::thread::Builder::new().name("engine".into())
            // shortcut: a disk that cannot be read ends the program. One that cannot be written to is told and tried again.
            .spawn(move || if let Err(trouble) = { haste(Haste::Now); work }(&folder, &asked, &answer, gmail) {
                eprintln!("The mail cannot be read: {trouble}");
                let damaged = is_damaged(&trouble.to_string());
                DispatchQueue::main().exec_async(move || crate::unreadable(damaged));
            })?;
        Ok(Self { accounts: RefCell::new(accounts), kept_labels: RefCell::default(), logos: RefCell::default(), fetched: RefCell::default(), dir, store, ask, events, answers, aside: RefCell::default(), number: Cell::new(0), among_drafts: Cell::new(false), first: Cell::new(kept), signing_in: Cell::new(None) })
    }

    /// Whether this copy of the program is known to Microsoft.
    pub fn has_microsoft(&self) -> bool {
        microsoft(&self.dir).is_some()
    }

    /// What to send to the administrator of a company or a school, so that everybody there may use this app.
    pub fn request(&self) -> Option<String> {
        Some(format!(
            "Please approve Mailwoot for our organization. It is a mail app for the Mac (https://mailwoot.com), and Microsoft lets only an administrator approve it.\n\n\
             Sign in here with an administrator account and accept:\n{}\n\n\
             Mailwoot asks to read and send the mail of the person who signs in. Each person still signs in and opens only the mail that this person may open anyway. \
             After you accept, the browser goes to \"localhost\" and may say that it cannot open the page. The approval is saved by then.\n",
            microsoft(&self.dir)?.approval()
        ))
    }

    /// How the service of this address is called: "Gmail", "Outlook", "iCloud" and so on.
    pub fn service(&self, address: &str) -> String {
        self.accounts.borrow().iter().find(|own| own.address.eq_ignore_ascii_case(address)).map_or("Gmail", |own| own.service()).into()
    }

    /// Lets the person sign in with Google in their browser, with this address if it is known. The account comes by itself after that.
    pub fn sign_in(&self, address: Option<&str>) -> Result<(), String> {
        let google = google(&self.dir)
            .ok_or_else(|| format!("This copy of Mailwoot was built without its registration at Google. The download from mailwoot.com has it. Whoever builds the app puts their own at {}", self.dir.join("google.json").display()))?;
        self.in_browser("Google", |random| google.door(address, random, net::sha256), { let google = google.clone(); move |code| Event::Code(google, code) })
    }

    /// The same at Microsoft.
    pub fn sign_in_microsoft(&self, way: Way, address: Option<&str>) -> Result<(), String> {
        let microsoft = microsoft(&self.dir).ok_or("This copy of Mailwoot was built without its registration at Microsoft, so it cannot sign in there yet.")?;
        self.in_browser(MICROSOFT, |random| microsoft.door(way, address, random, net::sha256), { let microsoft = microsoft.clone(); move |code| Event::Admit(microsoft, way, code) })
    }

    fn in_browser(&self, who: &str, door: impl FnOnce(&[u8; 48]) -> std::io::Result<Door>, then: impl FnOnce(Code) -> Event + Send + 'static) -> Result<(), String> {
        let mut random = [0; 48];
        // SAFETY: the system fills as many bytes as it is told.
        if unsafe { libc::getentropy(random.as_mut_ptr().cast(), random.len()) } != 0 {
            return Err("macOS could not make a safe key for this. Please try again.".into());
        }
        let door = door(&random).map_err(|e| e.to_string())?;
        let page = NSURL::URLWithString(&NSString::from_str(&door.page)).ok_or_else(|| format!("The page of {who} could not be opened."))?;
        if !crate::demo::browser(&format!("{}&hl=en", door.page)).unwrap_or_else(|| NSWorkspace::sharedWorkspace().openURL(&page)) {
            return Err("Your browser did not open. Choose a default browser in System Settings and try again.".into());
        }
        self.signing_in.set(Some(Instant::now()));
        let (events, ask) = (self.events.clone(), self.ask.clone());
        std::thread::spawn(move || {
            let end = door.wait();
            if matches!(end, Ok(Ok(_))) {
                DispatchQueue::main().exec_async(crate::welcome::arrived);
            }
            match end {
                Ok(Ok(code)) => drop(events.send(then(code))),
                Ok(Err(reason)) if is_company(&reason) => drop(ask.send(Ask::Tell(Tell::NotJoined(String::new(), WhyNot::Company)))),
                Ok(Err(_)) => drop(ask.send(Ask::Tell(Tell::NotSignedIn(String::new())))),
                Err(_) => return,
            }
            crate::forward();
        });
        Ok(())
    }

    /// Marks everything in a place as read.
    pub fn read_all(&self, place: Place) {
        self.send(Ask::Read(place));
    }

    /// Starts asking Gmail.
    pub fn go_online(&self) {
        self.send(Ask::Gmail);
    }

    /// All mails of the conversation of `mail`, oldest first, or that one alone where the person wants each mail by itself.
    fn around(&self, mail: u32) -> Vec<(Mail, Head)> {
        let mut mails = self.store.conversation(mail).unwrap_or_default();
        if settings::is_apart() {
            mails.retain(|(one, _)| one.id == mail);
        }
        mails
    }

    /// The mails of the conversation of `mail`, oldest first. In Trash and Spam that means the ones that lie there, elsewhere all the others.
    fn together(&self, mail: u32) -> Vec<Mail> {
        let mut mails: Vec<_> = self.around(mail).into_iter().map(|(mail, _)| mail).collect();
        let aside = |mail: &Mail| mail.flags & (TRASH | SPAM) != 0;
        let here = mails.iter().find(|one| one.id == mail).is_some_and(aside);
        mails.retain(|mail| aside(mail) == here);
        mails
    }

    /// What the person means with a mail. Among the drafts, and where nothing but drafts is in the conversation, that is what is not sent yet. Everywhere
    /// else it is all the rest, and drafts only go along to Trash: no label can be put on them.
    fn meant(&self, mail: u32, to_trash: bool) -> Vec<Mail> {
        let mut mails = self.together(mail);
        let drafts = mails.iter().filter(|one| one.flags & DRAFT != 0).count();
        let named = drafts > 0 && (drafts == mails.len() || self.among_drafts.get());
        mails.retain(|one| if one.flags & DRAFT != 0 { named || to_trash } else { !named });
        mails
    }

    /// The flags of a row in the list. It only has the one of a draft where that is what the person means with it.
    pub fn meant_by(&self, row: &Row) -> u16 {
        let drafts = row.flags & DRAFT != 0 && self.meant(row.mail, false).iter().all(|one| one.flags & DRAFT != 0);
        if drafts { row.flags } else { row.flags & !DRAFT }
    }

    /// Does something with the conversations of these mails, in one step that can be taken back.
    pub fn act(&self, mails: &[u32], action: Action) {
        let each = mails.iter().flat_map(|mail| {
            let mut mails = self.meant(*mail, action == Action::Trash);
            // No service takes a label for a draft. The pin is our own.
            mails.retain(|mail| mail.flags & DRAFT == 0 || matches!(action, Action::Trash | Action::Pin | Action::Unpin));
            // A star belongs to one mail. Edison and Gmail put it on the newest, and so do we with a pin.
            if matches!(action, Action::Flag | Action::Pin | Action::Remind(_)) {
                mails.drain(..mails.len().saturating_sub(1));
            }
            mails
        });
        let each: Vec<Mail> = each.collect();
        if action == Action::Trash {
            self.let_go(each.iter().filter(|mail| mail.flags & DRAFT != 0).map(|mail| mail.id).collect());
        }
        self.tell(Event::Act(each.iter().map(|mail| mail.id).collect(), action));
    }

    /// Deletes one draft and leaves the rest of its conversation as it is.
    pub fn discard(&self, draft: u32) {
        self.let_go(vec![draft]);
        self.tell(Event::Act(vec![draft], Action::Trash));
    }

    /// The windows in which these drafts are written close, unless something in them is not saved.
    fn let_go(&self, drafts: Vec<u32>) {
        let drafts: Vec<(u32, String)> = drafts.into_iter().map(|draft| (draft, self.marker_of(draft))).collect();
        if !drafts.is_empty() {
            // They ask for these mails themselves, so they have to wait until nobody else does.
            DispatchQueue::main().exec_async(move || crate::composer::let_go(&drafts));
        }
    }

    /// The marker by which the outbox knows a draft, or nothing if it does not.
    pub fn marker_of(&self, draft: u32) -> String {
        self.store.marker_of(draft).ok().flatten().unwrap_or_default()
    }

    /// The mails that should have left by now, and the drafts that could not be saved.
    pub fn unsent(&self) -> Vec<Unsent> {
        self.store.unsent(i64::from(when::now()) * 1000).unwrap_or_default()
    }

    /// One of them with its head, its text and its files, as far as it was written.
    pub fn begun(&self, id: i64) -> Option<Begun> {
        unpacked(&self.store.outgoing_text(id).ok()??)
    }

    /// What any of these conversations has, what all of them have, and their account if it is the same one.
    pub fn flags(&self, mails: &[u32]) -> (u16, u16, Option<u16>) {
        let (mut any, mut all, mut account) = (0, u16::MAX, None);
        for (n, mail) in mails.iter().enumerate() {
            let mails = self.meant(*mail, false);
            let flags = mails.iter().fold(0, |flags, mail| flags | mail.flags);
            (any, all) = (any | flags, all & flags);
            let own = mails.first().map(|mail| mail.account);
            account = if n == 0 { own } else { account.filter(|account| Some(*account) == own) };
        }
        (any, all, account)
    }

    /// The labels of an account, with their numbers and Gmail's names for them. The sidebar asks at every move of the pointer.
    pub fn labels(&self, account: u16) -> Vec<(u32, String, String)> {
        self.kept_labels.borrow_mut().entry(account).or_insert_with(|| self.store.labels(account).unwrap_or_default()).clone()
    }

    /// Gives the accounts the names, the colours and the order of now.
    pub fn dress(&self) {
        if let Ok(mut accounts) = self.store.accounts() {
            settings::with(|settings| settings.dress(&mut accounts));
            *self.accounts.borrow_mut() = accounts;
        }
    }

    /// They are read again when they are asked for next.
    pub fn forget_labels(&self) {
        self.kept_labels.borrow_mut().clear();
    }

    /// The labels that any mail of these conversations has.
    pub fn labels_on(&self, mails: &[u32]) -> HashSet<u32> {
        mails.iter().flat_map(|mail| self.together(*mail)).flat_map(|mail| self.store.labels_of(mail.id).unwrap_or_default()).collect()
    }

    /// How to leave the list that a mail came from, the best way first.
    pub fn leave(&self, mail: u32) -> Vec<Leave> {
        self.store.leave(mail).map(|kept| leave::ways(&kept)).unwrap_or_default()
    }

    /// How far leaving is with whoever wrote this mail, for the address that it came to. A sender who still writes long after that can be told again.
    fn leaving(&self, address: &str, account: u16, date: u32) -> Leaving {
        let who = address.to_lowercase();
        match crate::leaving::stage(&who, Some(account)) {
            Some(Stage::Waits | Stage::Asks | Stage::Reads) => return Leaving::Now,
            Some(Stage::Page(_, opened)) => return Leaving::Page(opened),
            Some(Stage::Left(_)) => return Leaving::Done,
            Some(Stage::Failed(_)) | None => {}
        }
        let own = self.accounts.borrow().iter().find(|own| own.id == account).map(|own| own.address.clone()).unwrap_or_default();
        if settings::with(|settings| settings.left.iter().any(|(one, to, when)| *one == who && *to == own && date <= when.saturating_add(PATIENCE))) { Leaving::Done } else { Leaving::No }
    }

    /// The same for a mail that is open.
    pub fn left(&self, mail: u32) -> Leaving {
        let Ok(one) = self.store.mail(mail) else { return Leaving::No };
        self.sender(mail).map_or(Leaving::No, |(_, address)| self.leaving(&address, one.account, one.date))
    }

    /// Who wrote a mail: name and address.
    pub fn sender(&self, mail: u32) -> Option<(String, String)> {
        addresses(&self.store.head(mail).ok()?.from).into_iter().next()
    }

    /// Everybody in the head of a mail with name and address, the sender first.
    pub fn named(&self, mail: u32) -> Vec<(String, String)> {
        let Ok(head) = self.store.head(mail) else { return vec![] };
        let mut all: Vec<(String, String)> = vec![];
        for one in addresses(&head.from).into_iter().chain(addresses(&head.to)) {
            if !all.iter().any(|had| had.1.eq_ignore_ascii_case(&one.1)) {
                all.push(one);
            }
        }
        all
    }

    /// The heading over the list.
    pub fn title(&self, place: Place) -> String {
        match (place.folder, place.account) {
            _ if place == START => "All Inboxes".into(),
            (Folder::Label(label), Some(account)) => self.labels(account).into_iter().find(|one| one.0 == label).map_or("Label".into(), |one| one.2),
            (folder, _) => folder.name().into(),
        }
    }

    /// For the thread that asks Gmail.
    pub fn tell(&self, event: Event) {
        let _ = self.events.send(event);
    }

    pub fn first(&self) -> Option<(Found, Unread)> {
        self.first.take()
    }

    /// Returns at once. The answer comes through `answered`.
    pub fn list(&self, place: Place, text: &str) {
        self.number.set(self.number.get() + 1);
        self.list_again(place, text);
    }

    /// The same list as the last one, whose rows may look different now. What is open and what is on the screen stay.
    pub fn list_again(&self, place: Place, text: &str) {
        self.among_drafts.set(if text.trim().is_empty() { place.folder == Folder::Drafts } else { text.contains("in:draft") });
        self.send(Ask::List { number: self.number.get(), place, text: text.into() });
    }

    /// How large the files of a mail are, if that is known here.
    pub fn sizes(&self, mail: u32) -> Vec<u32> {
        self.store.sizes(mail).unwrap_or_default()
    }

    /// Whether the window shows who writes through a list. Then the answer comes now, and again after every change.
    pub fn watch_senders(&self, on: bool) {
        if on {
            self.known();
        }
        let accounts = self.accounts.borrow();
        let left = |(who, own, when): &(String, String, u32)| Some((who.clone(), accounts.iter().find(|one| one.address.eq_ignore_ascii_case(own))?.id, *when));
        self.send(Ask::Senders(on.then(|| settings::with(|settings| (settings.left.iter().filter_map(left).collect(), settings.trusted.clone())))));
    }

    /// The mails that a rule would find among those that are here.
    pub fn fits(&self, rule: &settings::Rule, give: impl FnOnce(Vec<u32>) + Send + 'static) {
        let account = self.accounts.borrow().iter().find(|own| own.address == rule.account).map(|own| own.id);
        self.send(Ask::Fits(rule.text(), account, Box::new(give)));
    }

    /// Asks which files have the words of a search, in the conversations of these mails.
    pub fn cited(&self, marks: Vec<String>, mails: Vec<u32>) {
        self.send(Ask::Cited(marks, mails));
    }

    pub fn counts(&self) {
        self.send(Ask::Counts);
    }

    fn send(&self, ask: Ask) {
        self.ask.send(ask).expect("the engine runs as long as the program");
    }

    /// The next answer that still matters. Waits for it up to `wait`.
    pub fn answered(&self, wait: Duration) -> Option<Answer> {
        if let Some(answer) = self.aside.borrow_mut().pop_front() {
            return Some(answer);
        }
        loop {
            match self.answers.recv_timeout(wait).ok()? {
                Answer::List(found) if found.number != self.number.get() => {}
                answer => return Some(answer),
            }
        }
    }

    /// The list that was asked for last, if it comes within `wait`. Everything else that is said meanwhile keeps its turn.
    pub fn list_within(&self, wait: Duration) -> Option<Found> {
        let since = std::time::Instant::now();
        while let Ok(answer) = self.answers.recv_timeout(wait.checked_sub(since.elapsed())?) {
            match answer {
                Answer::List(found) if found.number == self.number.get() => return Some(found),
                Answer::List(_) => {}
                other => self.aside.borrow_mut().push_back(other),
            }
        }
        None
    }

    pub fn line(&self, row: Row) -> Line {
        let mails = self.around(row.mail);
        let mut line = line(row, &mails, &self.accounts.borrow());
        // A logo beside a false sender would help the lie.
        line.trusted = line.flags & SPAM == 0 && self.store.is_checked(line.said_by) && self.known().doubt(&line.who.0, &line.who.1, false).is_none();
        if line.draft && let Some((mail, _)) = mails.first() {
            line.leaves = self.store.leaves(mail.account, mail.thread, i64::from(when::now()) * 1000).ok().flatten();
            line.stuck = self.store.hangs(mail.account, mail.thread).unwrap_or(false);
            line.flags = self.meant_by(&row);
        }
        if settings::with(|settings| settings.show_important) && let Some(label) = self.important_label(line.account) {
            line.important = mails.iter().any(|(mail, _)| self.store.labels_of(mail.id).is_ok_and(|labels| labels.contains(&label)));
        }
        line
    }

    pub fn color(&self, account: u16) -> u32 {
        self.accounts.borrow().iter().find(|own| own.id == account).map_or(0xb0bec5, |own| own.color)
    }

    /// Who wrote a mail, its subject and how it begins. `None` when it is gone again.
    pub fn brief(&self, mail: u32) -> Option<(String, String, String)> {
        let (head, about) = (self.store.head(mail).ok()?, self.store.mail(mail).ok()?);
        let (name, address) = addresses(&head.from).into_iter().next().unwrap_or_default();
        Some((shown(&name, &address, false, about.account, &self.accounts.borrow()), head.subject, head.preview))
    }

    /// Whether the last word of this conversation is the person's own.
    pub fn is_mine(&self, mail: u32) -> bool {
        self.meant(mail, false).last().is_some_and(|last| last.flags & (SENT | DRAFT) == SENT)
    }

    /// Whom the person wrote to and what about, if this is a mail of their own that nobody answered.
    pub fn unanswered(&self, mail: u32) -> Option<(String, String)> {
        let (head, about) = (self.store.head(mail).ok()?, self.store.mail(mail).ok()?);
        let to: Vec<String> = addresses(&head.to).iter().map(|(name, address)| shown(name, address, false, about.account, &self.accounts.borrow())).collect();
        (about.flags & (SENT | BACK) == SENT | BACK).then(|| (to.join(", "), head.subject))
    }

    /// The code that a mail of today brings to sign in with.
    pub fn code(&self, mail: u32) -> Option<String> {
        self.code_in(&self.store.mail(mail).ok()?, &self.store.head(mail).ok()?, when::now())
    }

    fn code_in(&self, mail: &Mail, head: &Head, now: u32) -> Option<String> {
        // Older ones let nobody in any more. The text is only read when the first words speak of a code.
        let fresh = mail.date + 86_400 > now && mail.flags & (SENT | DRAFT | SPAM) == 0;
        (fresh && code::may(&format!("{} {}", head.subject, head.preview))).then(|| code::find(&head.subject, &text::from_html(&self.body(mail.id))))?
    }

    /// Whether a mail was made to look like one of somebody else.
    pub fn is_fake(&self, mail: u32) -> bool {
        let (Ok(head), Ok(about)) = (self.store.head(mail), self.store.mail(mail)) else { return false };
        let (name, address) = addresses(&head.from).into_iter().next().unwrap_or_default();
        self.warning(&self.known(), &about, &name, &address).is_some_and(|warning| warning.strong)
    }

    /// The account of a mail, and all mails of its conversation.
    pub fn conversation(&self, mail: u32) -> Option<(u16, Vec<u32>)> {
        let mails = self.around(mail);
        Some((mails.first()?.0.account, mails.iter().map(|(mail, _)| mail.id).collect()))
    }

    /// Reads again who is who in the person's mail, beside everything else.
    pub fn know(&self) {
        if KNOWING.swap(true, Ordering::Relaxed) {
            return;
        }
        let own: Vec<String> = self.accounts.borrow().iter().map(|own| own.address.clone()).collect();
        let (file, names) = (self.dir.join("mail.db"), self.dir.join("names"));
        std::thread::spawn(move || {
            haste(Haste::Later);
            if let Ok(names) = std::fs::read_to_string(names) {
                Names::learn(&names);
            }
            if let Ok(friends) = Store::open(&file).and_then(|store| store.friends()) {
                let known = Arc::new(Known::new(&friends, &own));
                // The mail of a new account is still coming in, and until then almost everybody is a stranger.
                let again = Instant::now() + Duration::from_secs(if friends.len() < 100 { 15 } else { 600 });
                KNOWN.write().unwrap_or_else(|broken| broken.into_inner()).replace((again, known));
            }
            KNOWING.store(false, Ordering::Relaxed);
        });
    }

    /// What was read before, which is read again after a while.
    pub fn known(&self) -> Arc<Known> {
        let now = KNOWN.read().unwrap_or_else(|broken| broken.into_inner()).clone();
        if now.as_ref().is_none_or(|(again, _)| *again < Instant::now()) {
            self.know();
        }
        now.map(|(_, known)| known).unwrap_or_default()
    }

    fn warning(&self, known: &Known, mail: &Mail, name: &str, address: &str) -> Option<Warning> {
        odd(&self.store, known, settings::with(|settings| settings.trusted.iter().any(|one| one.eq_ignore_ascii_case(address))), mail, name, address)
    }

    /// A mail shows this picture first. From those that the person knows the app learns their logo, and with a stranger it looks whose it is.
    pub fn wears(&self, mail: u32, print: Print) -> Option<Warning> {
        let (about, head) = (self.store.mail(mail).ok()?, self.store.head(mail).ok()?);
        let (_, address) = addresses(&head.from).into_iter().next()?;
        if about.flags & (SENT | DRAFT | SPAM) != 0 || self.store.is_unproven(mail) {
            return None;
        }
        let (known, mut logos) = (self.known(), self.logos.borrow_mut());
        let logos = logos.get_or_insert_with(|| Logos::open(self.dir.join("logos")));
        if let Some(place) = known.place_with_logo(&address) {
            if let Some((file, text)) = logos.learn(print, &place) {
                std::thread::spawn(move || std::fs::write(file, text));
            }
            return None;
        }
        let trusted = settings::with(|settings| settings.trusted.iter().any(|one| one.eq_ignore_ascii_case(&address)));
        known.wears(logos, print, &address, &head.subject).filter(|_| !trusted).map(Warning::new)
    }

    /// The names and addresses under which the person writes from this account.
    fn mine(&self, account: u16) -> Vec<(String, String)> {
        let own = self.accounts.borrow().iter().find(|own| own.id == account).map(|own| own.address.clone()).unwrap_or_default();
        settings::with(|settings| [(settings.sender(&own), own.clone())].into_iter().chain(settings.aliases(&own)).collect())
    }

    /// The invitation in a conversation that the person can answer, with what they have said to it.
    pub fn asks(&self, mail: u32) -> Option<(u32, Said)> {
        // Most conversations have no invitation, and then nothing more is read.
        self.around(mail).iter().any(|(one, _)| self.store.event(one.id).is_some()).then_some(())?;
        self.talk(mail, false).mails.into_iter().rev().find_map(|letter| letter.meeting.filter(|meeting| meeting.asks).map(|meeting| (letter.id, meeting.said)))
    }

    /// The mail that tells an organizer whether the person comes, and the account that it leaves from.
    pub fn reply(&self, mail: u32, said: Said) -> Option<(u16, String, compose::Letter)> {
        let (invite, account) = (invite::read(&self.store.event(mail)?.0)?, self.store.mail(mail).ok()?.account);
        let mine = self.mine(account);
        // The address that was invited answers, or else the one of the account.
        let (name, address) = mine.iter().find(|own| invite.guests.iter().any(|guest| guest.address.eq_ignore_ascii_case(&own.1))).or(mine.first())?;
        let name = if name.is_empty() { mine[0].0.as_str() } else { name };
        Some((account, address.clone(), invite.letter((name, address), said, when::now())))
    }

    /// The conversation of a mail. What lies in Trash or Spam is only in it when the mail itself does, or when `all` of it is wanted.
    pub fn talk(&self, mail: u32, all: bool) -> Talk {
        let (accounts, now) = (self.accounts.borrow(), when::now());
        let found = self.around(mail);
        let aside = |mail: &Mail| mail.flags & (TRASH | SPAM) != 0;
        let here = found.iter().find(|(one, _)| one.id == mail).is_some_and(|(one, _)| aside(one));
        let subject = found.first().map(|(_, head)| head.subject.clone()).unwrap_or_default();
        let shown_ones = found.iter().filter(|(one, _)| all || aside(one) == here).count();
        let (images, down) = settings::with(|settings| (settings.autoload_images, settings.newest_first));
        let known = self.known();
        let events: Vec<_> = found.iter().map(|(one, _)| self.store.event(one.id).and_then(|(calendar, said)| {
            if calendar.is_empty() {
                self.tell(Event::Invite(one.id));
            }
            Some((one.id, invite::read(&calendar)?, said))
        })).collect();
        let mut mails: Vec<_> = found.iter().filter(|(one, _)| all || aside(one) == here).map(|(one, head)| {
            let (name, address) = addresses(&head.from).into_iter().next().unwrap_or_default();
            let (letter, disc) = picture(&name, &address);
            let reply = self.store.reply(one.id).unwrap_or_default();
            let crowd = Crowd::new(&head.from, &reply, &head.to, one.date, one.flags & DRAFT != 0, |(name, address)| shown(name, address, false, one.account, &accounts));
            let warning = self.warning(&known, one, &name, &address);
            let at = events.iter().position(|event| event.as_ref().is_some_and(|event| event.0 == one.id));
            let meeting = at.and_then(|at| events[at].as_ref().map(|event| (at, event))).map(|(at, (_, invite, said))| {
                let mine = self.mine(one.account);
                let mine: Vec<&str> = mine.iter().map(|(_, address)| address.as_str()).collect();
                let later: Vec<Invite> = events[at + 1..].iter().flatten().map(|event| event.1.clone()).collect();
                // An answer tells whoever asks that somebody reads here.
                Meeting::new(invite, *said, &mine, &later, one.flags & (SPAM | TRASH | SENT) == 0 && warning.as_ref().is_none_or(|warning| !warning.strong))
            });
            Letter {
                meeting,
                missing: self.missing(one.id),
                id: one.id,
                from: shown(&name, &address, false, one.account, &accounts),
                address: if name.is_empty() || name.eq_ignore_ascii_case(&address) || one.flags & (SENT | DRAFT) != 0 { String::new() } else { address.clone() },
                crowd,
                time: when::in_mail(one.date, now),
                short: when::in_list(one.date, now),
                letter,
                disc,
                who: (address.clone(), one.flags & SPAM == 0 && warning.is_none() && self.store.is_checked(one.id)),
                preview: head.preview.clone(),
                files: head.files.lines().map(str::to_owned).collect(),
                unread: one.flags & UNREAD != 0,
                list: (!self.leave(one.id).is_empty()).then(|| self.leaving(&address, one.account, one.date)),
                draft: one.flags & DRAFT != 0,
                fate: if one.flags & DRAFT != 0 { self.store.fate(one.id) } else { (None, false) },
                code: self.code_in(one, head, now),
                waits: self.store.waits(one.id).map(|until| when::in_mail(until, now)),
                several: {
                    let is_mine = |address: &str| accounts.iter().any(|own| own.address.eq_ignore_ascii_case(address));
                    let mut others: Vec<String> = [&head.from, &head.to].into_iter().flat_map(|line| addresses(line)).map(|(_, address)| address.to_lowercase()).filter(|address| !is_mine(address)).collect();
                    others.sort_unstable();
                    others.dedup();
                    others.len() > 1
                },
                outside: images && one.flags & SPAM == 0 && warning.as_ref().is_none_or(|warning| !warning.strong),
                warning,
            }
        }).collect();
        if down {
            mails.reverse();
        }
        Talk { subject, tags: self.tags(mail), mails, down, aside: if here { 0 } else { found.len() - shown_ones } }
    }

    /// The labels of a conversation, and whether Gmail thinks that it is important.
    pub fn tags(&self, mail: u32) -> Tags {
        let (show, important) = settings::with(|settings| (settings.show_labels, settings.show_important));
        let (mails, on) = (self.together(mail), self.labels_on(&[mail]));
        let Some(first) = mails.first() else { return Tags::default() };
        let mut labels = vec![];
        if show {
            labels.extend(mails.iter().any(|mail| mail.flags & INBOX != 0).then(|| (INBOX_TAG, "Inbox".into())));
            labels.extend(self.labels(first.account).into_iter().filter(|label| on.contains(&label.0)).map(|label| (label.0, label.2)));
        }
        Tags { labels, important: important && self.important_label(first.account).is_some_and(|label| on.contains(&label)) }
    }

    fn important_label(&self, account: u16) -> Option<u32> {
        self.store.label(account, "IMPORTANT").ok().flatten()
    }

    /// The number of the label for what matters, if these conversations are all of one account.
    pub fn important(&self, mails: &[u32]) -> Option<u32> {
        self.important_label(self.flags(mails).2?)
    }

    /// Whether the person wants to hear about this mail.
    pub fn is_told(&self, mail: u32) -> bool {
        let Ok(one) = self.store.mail(mail) else { return false };
        if self.sender(mail).is_some_and(|(_, address)| settings::with(|settings| settings.muted.contains(&address.to_lowercase()))) {
            return false;
        }
        let how = self.accounts.borrow().iter().find(|own| own.id == one.account).map(|own| settings::with(|settings| settings.accounts.get(&own.address).map(|own| own.notify.clone()).unwrap_or_default()));
        match how.as_deref() {
            Some("none") => false,
            Some("important") => self.important_label(one.account).is_some_and(|label| self.store.labels_of(mail).is_ok_and(|labels| labels.contains(&label))),
            _ => true,
        }
    }

    pub fn is_draft(&self, mail: u32) -> bool {
        self.store.mail(mail).is_ok_and(|mail| mail.flags & DRAFT != 0)
    }

    /// The page of Gmail in the browser with this conversation. Other services have none that can be known.
    pub fn link(&self, mail: u32) -> Option<String> {
        let one = self.store.mail(mail).ok()?;
        let address = self.accounts.borrow().iter().find(|own| own.id == one.account && own.service.is_empty())?.address.clone();
        Some(format!("https://mail.google.com/mail/u/{address}/#all/{:x}", one.thread))
    }

    /// What an answer to a mail starts with: its account, its conversation at Gmail, its date, its head and its text.
    pub fn about(&self, mail: u32) -> Option<(u16, u64, u32, Origin, String)> {
        let (one, head) = (self.store.mail(mail).ok()?, self.store.head(mail).ok()?);
        let (to, cc) = groups(&head.to).map_or((head.to.clone(), String::new()), |[to, cc, _]| (to.into(), cc.into()));
        let origin = Origin { from: head.from, reply_to: self.store.reply(mail).unwrap_or_default(), to, cc, subject: head.subject, ..Origin::default() };
        Some((one.account, one.thread, one.date, origin, self.body(mail)))
    }

    /// Everybody the person ever wrote to or heard from.
    pub fn people(&self) -> People {
        self.store.people().unwrap_or_default()
    }

    /// When the person wants to hear that nobody answered the mail with this marker. 0 for not.
    pub fn reminds(&self, marker: &str) -> u32 {
        self.store.reminds(marker)
    }

    /// When the mail with this marker leaves, if it was scheduled.
    pub fn scheduled(&self, marker: &str) -> Option<i64> {
        let now = i64::from(when::now()) * 1000;
        self.store.scheduled(now).ok()?.into_iter().find(|one| one.1 == marker).map(|one| one.2)
    }

    /// Why there is no text of this mail, if there is none.
    pub fn missing(&self, mail: u32) -> Option<Missing> {
        (!self.store.has_text(mail)).then(|| self.fetched.borrow().get(&mail).copied().unwrap_or(Missing::Coming))
    }

    /// Gets the text of an old mail from Gmail, unless somebody has asked for it already. `then` hears of it on the main thread.
    pub fn fetch(&self, mail: u32, then: impl FnOnce() + Send + 'static) {
        if self.fetched.borrow().contains_key(&mail) {
            return;
        }
        self.fetched.borrow_mut().insert(mail, Missing::Coming);
        self.tell(Event::Whole(mail, Box::new(move |_| DispatchQueue::main().exec_async(move || {
            crate::with_mails(|mails| {
                let mut fetched = mails.fetched.borrow_mut();
                if mails.store.has_text(mail) {
                    fetched.remove(&mail);
                } else {
                    fetched.insert(mail, if crate::is_offline() { Missing::Offline } else { Missing::Failed });
                }
            });
            then();
        }))));
    }

    /// Asks the mail service who stood in To and who in Cc of a mail that came before the store kept that. `then` hears of it on the main thread.
    pub fn tell_apart(&self, mail: u32, then: impl FnOnce() + Send + 'static) {
        self.tell(Event::Whole(mail, Box::new(move |_| DispatchQueue::main().exec_async(then))));
    }

    /// What did not come may be asked for again.
    pub fn fetch_again(&self) {
        self.fetched.borrow_mut().retain(|_, missing| *missing == Missing::Coming);
    }

    pub fn body(&self, mail: u32) -> String {
        self.store.body(mail).ok().flatten().unwrap_or_default()
    }

    /// Where the app keeps what belongs to it.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

/// The file with the top of the first list.
/// Whether this is what SQLite says about a file that can no longer be read.
pub fn is_damaged(trouble: &str) -> bool {
    ["malformed", "not a database"].iter().any(|words| trouble.contains(words))
}

pub const FIRST: &str = "first";

/// While mail streams in, the window gets a new picture at most this often.
const PAUSE: Duration = Duration::from_millis(500);

/// Mails are compared with a phrase for so long before the list shows what is sure, and then in parts, so that the next key never waits.
const FIRST_LOOK: Duration = Duration::from_millis(4);
const NEXT_LOOK: Duration = Duration::from_millis(25);
/// Files are looked through for the words of a search for so long at a time.
const FILES_LOOK: Duration = Duration::from_millis(8);
/// The list grows at most this often.
const GROWS: Duration = Duration::from_millis(100);

/// What the thread that asks Gmail starts with.
struct Gmail {
    ask: Sender<Ask>,
    events: Sender<Event>,
    come: Receiver<Event>,
}

/// The thread of the engine. While a person types, only the last question gets an answer.
fn work(dir: &Path, asked: &Receiver<Ask>, answer: &Sender<Answer>, gmail: Gmail) -> Result<(), Box<dyn Error>> {
    let store = Store::open(&dir.join("mail.db"))?;
    let mut apart = settings::is_apart();
    let mut index = store.load(apart)?;
    let mut warned = None;
    let mut words = None;
    let mut gmail = Some(gmail);
    let (mut number, mut place, mut text) = (0, START, String::new());
    let (mut shown, mut counted) = (Arc::<Vec<Row>>::default(), Unread::default());
    let mut top = vec![];
    let mut watched = None;
    // Conversations that were read while the list was open.
    let mut read = HashSet::new();
    // And the ones among them that stood at the top, because they had been put off.
    let mut risen = HashSet::new();
    // Conversations whose rows have more to say than before.
    let mut filled = HashSet::new();
    let (mut stale, mut refreshed, mut up) = (false, Instant::now(), false);
    // What the search knows for sure, what its service found that is not here yet, and whether mails are left to compare or the window still waits.
    let (mut sure, mut awaited) = (Sure::default(), vec![]);
    let (mut is_left, mut owed, mut grown) = (false, false, Instant::now());
    // The words of the search that is open, and the mails whose files are still to be looked through for them.
    let mut citing: (Vec<String>, VecDeque<u32>) = Default::default();
    let events = gmail.as_ref().map(|gmail| gmail.events.clone()).ok_or("the engine starts once")?;
    loop {
        let next = if is_left || !citing.1.is_empty() {
            asked.try_recv().map_err(|none| if none == TryRecvError::Empty { RecvTimeoutError::Timeout } else { RecvTimeoutError::Disconnected })
        } else if stale { asked.recv_timeout(PAUSE.saturating_sub(refreshed.elapsed())) } else { asked.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        if matches!(next, Err(RecvTimeoutError::Disconnected)) {
            return Ok(());
        }
        let (mut list, mut counts, mut senders) = (false, false, false);
        if settings::is_apart() != apart {
            // The person wants the rows to be conversations, or single mails. All of it is here, so nothing has to come again.
            apart = !apart;
            index = store.load(apart)?;
            (shown, list, counts) = (Arc::default(), true, true);
            (read.clear(), risen.clear(), filled.clear());
        }
        for ask in next.into_iter().chain(asked.try_iter()) {
            match ask {
                Ask::List { number: n, place: p, text: t } => {
                    if (p, &t) != (place, &text) {
                        read.clear();
                        risen.clear();
                    }
                    if t != text {
                        sure.forget_told();
                        awaited.clear();
                    }
                    (list, number, place, text) = (true, n, p, t);
                }
                Ask::Counts => counts = true,
                Ask::Senders(left) => (senders, watched) = (true, left.map(|(left, trusted)| count_senders(dir, left, trusted, answer.clone()))),
                Ask::Fits(text, account, give) => {
                    let now = when::now();
                    let context = Context { now, offset: &when::offset, account, place: &|_| None };
                    give(query::mails(&text, &index, open_words(&mut words, dir)?, &context, &|mail, body| store.read(mail, body).unwrap_or_default()));
                }
                Ask::Cited(marks, mails) => {
                    if marks != citing.0 {
                        citing = (marks, VecDeque::new());
                    }
                    citing.1.extend(mails);
                }
                Ask::Gmail => up = true,
                Ask::Tell(Tell::News(news)) => {
                    news.changed.iter().for_each(|mail| index.put(mail));
                    news.gone.iter().for_each(|mail| index.remove(*mail));
                    sure.forget(&news.filled);
                    filled.extend(news.filled.iter().filter(|mail| index.flags(**mail) & GONE == 0).map(|mail| index.thread(*mail)));
                    if !news.new.is_empty() {
                        answer.send(Answer::New(news.new))?;
                    }
                    stale = true;
                }
                Ask::Tell(Tell::Acted(mails, only_read)) => {
                    for mail in &mails {
                        if only_read && index.flags(mail.id) & BACK != 0 {
                            risen.insert(index.thread(mail.id));
                        }
                        index.put(mail);
                        if only_read { read.insert(index.thread(mail.id)) } else { read.remove(&index.thread(mail.id)) };
                    }
                    (list, counts, senders) = (true, true, true);
                }
                Ask::Tell(Tell::Accounts(accounts)) => {
                    answer.send(Answer::Accounts(accounts))?;
                    (list, counts) = (true, true);
                }
                Ask::Tell(Tell::Labels) => {
                    answer.send(Answer::Labels)?;
                    list = true;
                }
                Ask::Tell(Tell::Back(mails)) => {
                    mails.iter().for_each(|mail| index.put(mail));
                    answer.send(Answer::New(mails.iter().map(|mail| mail.id).collect()))?;
                    (list, counts) = (true, true);
                }
                Ask::Tell(Tell::Fits { text: t, account, mails, means }) => if t == text {
                    awaited.extend(mails.into_iter().map(|mail| (account, mail, means)));
                    list = true;
                }
                Ask::Tell(Tell::Unsent(marker, why)) => answer.send(Answer::Unsent(marker, why))?,
                Ask::Tell(Tell::Unkept(marker, why)) => answer.send(Answer::Unkept(marker, why))?,
                Ask::Tell(Tell::Sent(marker)) => answer.send(Answer::Sent(marker))?,
                Ask::Tell(Tell::Late(marker)) => answer.send(Answer::Late(marker))?,
                Ask::Tell(Tell::SignIn(address)) => answer.send(Answer::SignIn(address))?,
                Ask::Tell(Tell::Face(address, at)) => answer.send(Answer::Face(address, at))?,
                Ask::Tell(Tell::SignedIn(address)) => answer.send(Answer::SignedIn(address))?,
                Ask::Tell(Tell::NotJoined(address, why)) => answer.send(Answer::NotJoined(address, why))?,
                Ask::Tell(Tell::NotSignedIn(why)) => answer.send(Answer::NotSignedIn(why))?,
                Ask::Tell(Tell::Doing(doing)) => answer.send(Answer::Doing(doing))?,
                Ask::Tell(Tell::Brought(brought)) => answer.send(Answer::Brought(brought))?,
                Ask::Read(place) => {
                    let threads = index.place(&place.folder.filter(place.account, when::midnight(when::now(), 0)));
                    let mut unread = vec![];
                    for row in threads.iter().filter(|row| row.flags & UNREAD != 0) {
                        if apart {
                            unread.push(row.mail);
                            continue;
                        }
                        unread.extend(store.conversation(row.mail)?.into_iter().map(|(mail, _)| mail).filter(|mail| mail.flags & UNREAD != 0).map(|mail| mail.id));
                    }
                    let _ = events.send(Event::Act(unread, Action::Read));
                }
                Ask::Tell(Tell::Trouble(trouble)) => answer.send(Answer::Trouble(trouble))?,
                Ask::Tell(Tell::Disk(trouble)) => {
                    if is_damaged(&trouble) {
                        return Err(trouble.into());
                    }
                    // What came just before may not have been saved.
                    index = store.load(apart)?;
                    stale = true;
                    eprintln!("Mail cannot be saved: {trouble}");
                    // The engine says so every ten seconds. The person hears it once.
                    if warned.is_none_or(|at: Instant| at.elapsed() > Duration::from_secs(600)) {
                        warned = Some(Instant::now());
                        answer.send(Answer::Trouble("Mail cannot be saved on this Mac right now. Look whether its disk is full. Mailwoot tries again every ten seconds.".into()))?;
                    }
                }
            }
        }
        let refresh = stale && refreshed.elapsed() >= PAUSE;
        let today = when::midnight(when::now(), 0);
        if list || refresh || is_left {
            let since = Instant::now();
            // What is here with its text is judged here. Of the others the service knows more.
            let mut trouble = None;
            awaited.retain(|(account, mail, means)| !list && !refresh || match store.here(*account, *mail) {
                Ok(None) => true,
                Ok(Some(mail)) => {
                    if !store.has_text(mail) {
                        sure.tell(mail, *means);
                    }
                    false
                }
                Err(e) => { trouble = Some(e); false }
            });
            if let Some(trouble) = trouble {
                return Err(trouble.into());
            }
            let context = Context {
                now: when::now(), offset: &when::offset, account: place.account,
                place: &|name| Folder::named(name).map(|folder| folder.filter(place.account, today)),
            };
            let hits = if text.is_empty() { None } else { search(&text, &mut index, open_words(&mut words, dir)?, &context, &mut sure, &|mail, body| store.read(mail, body).unwrap_or_default(), if is_left { NEXT_LOOK } else { FIRST_LOOK }) };
            let Hits { mut rows, mut alike, marks, is_left: left } = hits.unwrap_or_else(|| Hits { rows: index.place(&place.folder.filter(place.account, today)), ..Hits::default() });
            // As in Edison, a mail that was just read stays among the unread ones until the person leaves the list.
            for row in shown.iter().filter(|row| read.contains(&row.thread)) {
                if place_of(*row, &rows).is_none() {
                    let end = alike.as_ref().map_or(rows.len(), |(from, _)| *from);
                    let at = rows[..end].iter().position(|other| other.flags & (PINNED | BACK) == 0 && index.date(other.mail) <= index.date(row.mail)).unwrap_or(end);
                    if let Some((from, _)) = &mut alike {
                        *from += 1;
                    }
                    rows.insert(at, Row { flags: row.flags & !UNREAD, ..*row });
                }
            }
            if text.is_empty() && !matches!(place.folder, Folder::Trash | Folder::Spam | Folder::Drafts) {
                put_first(&mut rows, |thread| risen.contains(&thread));
            }
            let rows = Arc::new(rows);
            if place == START && text.is_empty() {
                top = rows[..rows.len().min(100)].to_vec();
            }
            let more = !filled.is_empty() && rows.iter().any(|row| filled.contains(&row.thread));
            filled.clear();
            is_left = left;
            owed |= list || more;
            // As long as nothing is sure, the window says that it is still looking. Mail that this list does not show changes nothing in it.
            let is_early = is_left && (rows.is_empty() || !list && grown.elapsed() < GROWS);
            if !is_early && (owed || rows != shown) {
                (owed, grown) = (false, Instant::now());
                shown = rows.clone();
                let heights = heights(&rows).parted(alike.as_ref().map(|(from, _)| *from));
                answer.send(Answer::List(Found { number, place, rows, heights, marks, alike, took: since.elapsed().as_secs_f64() * 1000.0 }))?;
            }
        }
        // The list is in the window while the numbers are worked out.
        tell_window();
        if !citing.1.is_empty() {
            // Whoever types on does not wait for the files of the last search.
            let (since, mut all) = (Instant::now(), vec![]);
            while since.elapsed() < FILES_LOOK && let Some(mail) = citing.1.pop_front() {
                all.push((mail, store.cited(mail, apart, &citing.0)?));
            }
            answer.send(Answer::Cited(citing.0.clone(), all))?;
            tell_window();
        }
        if counts || refresh {
            let now = index.unread();
            first::save(&dir.join(FIRST), &top, &now)?;
            if counts || now != counted {
                counted = now.clone();
                answer.send(Answer::Counts(now))?;
                tell_window();
            }
        }
        if let Some(watched) = watched.as_ref().filter(|_| senders || refresh) {
            let _ = watched.send(());
        }
        if refresh {
            (stale, refreshed) = (false, Instant::now());
        }
        // The first list is out. Now there is time to get the search ready, and then to ask Gmail.
        let words = open_words(&mut words, dir)?;
        if up && let Some(gmail) = gmail.take() {
            let (dir, words) = (dir.to_path_buf(), words.clone());
            std::thread::Builder::new().name("gmail".into()).spawn(move || ask_gmail(&dir, words, &gmail))?;
        }
    }
}

/// What is odd about the sender of a mail. The owner of a trusted address is known, and still somebody else could write in its name.
fn odd(store: &Store, known: &Known, trusted: bool, mail: &Mail, name: &str, address: &str) -> Option<Warning> {
    if mail.flags & (SENT | DRAFT) != 0 {
        return None;
    }
    let failed = store.is_unproven(mail.id);
    let doubt = match known.doubt(if trusted { "" } else { name }, address, failed) {
        // What the text shows weighs more than an address that could not be confirmed.
        None | Some(Doubt::Private { .. }) if !trusted && known.is_stranger(address) => {
            let body = store.body(mail.id).ok().flatten().unwrap_or_default();
            known.shows(&body, address).or_else(|| known.doubt(name, address, failed))
        }
        doubt => doubt,
    };
    doubt.map(Warning::new).filter(|warning| !trusted || !warning.excused)
}

/// Counts who writes through a list, once for every word that comes, until its other end is gone. In a large store that takes a tenth of a
/// second, the next click must not wait for it, and while mail pours in it takes no more than a third of one processor.
fn count_senders(dir: &Path, left: Vec<(String, u16, u32)>, trusted: Vec<String>, answer: Sender<Answer>) -> Sender<()> {
    let ((tell, told), file) = (channel(), dir.join("mail.db"));
    std::thread::spawn(move || {
        haste(Haste::Later);
        let Ok(store) = Store::open(&file) else { return };
        let (mut more, mut fakes, mut tries) = (told.recv().is_ok(), HashMap::<u32, bool>::new(), 0);
        while more {
            _ = told.try_iter().count();
            let since = Instant::now();
            let senders = store.senders(when::now().saturating_sub(90 * 86_400), &left);
            let known = KNOWN.read().unwrap_or_else(|broken| broken.into_inner()).clone().map(|(_, known)| known);
            let next = told.try_recv();
            // Another one with a newer list of who was left may be at work already.
            if matches!(next, Err(TryRecvError::Disconnected)) {
                return;
            }
            if let Ok(mut senders) = senders {
                if let Some(known) = &known {
                    for one in senders.iter_mut().filter(|one| !one.newest.is_empty()) {
                        let trusts = trusted.iter().any(|own| own.eq_ignore_ascii_case(&one.address));
                        let is_fake = |mail: &u32| *fakes.entry(*mail).or_insert_with(|| store.mail(*mail).is_ok_and(|mail| odd(&store, known, trusts, &mail, &one.name, &one.address).is_some_and(|warning| warning.strong)));
                        one.fake = one.newest.iter().any(is_fake);
                    }
                }
                _ = answer.send(Answer::Senders(senders));
                tell_window();
            }
            std::thread::sleep(since.elapsed() * 2);
            // Who the person knows is still being read, and before that nobody seems false.
            if known.is_none() && tries < 20 {
                tries += 1;
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            more = next.is_ok() || told.recv().is_ok();
        }
    });
    tell
}

/// How high the rows of the look of now are.
pub fn sizes() -> &'static Sizes {
    if settings::is_paper() { &PLAIN } else { &LINED }
}

fn heights(rows: &[Row]) -> Heights {
    let (lines, cards) = settings::looks();
    Heights::new(rows, lines, cards, sizes())
}

fn open_words<'a>(words: &'a mut Option<Arc<Words>>, dir: &Path) -> std::io::Result<&'a Arc<Words>> {
    if words.is_none() {
        *words = Some(Arc::new(Words::open(&dir.join("words"))?));
    }
    Ok(words.as_ref().expect("opened above"))
}

/// How this app is known to Google: the person's own file, or else the one that `tools/mac/release.sh` puts into the app for a download.
fn google(dir: &Path) -> Option<Google> {
    let inside = || Google::read(&std::env::current_exe().ok()?.parent()?.join("../Resources/google.json"));
    Google::read(&dir.join("google.json")).or_else(inside)
}

/// The same for Microsoft.
fn microsoft(dir: &Path) -> Option<Microsoft> {
    let inside = || Microsoft::read(&std::env::current_exe().ok()?.parent()?.join("../Resources/microsoft.json"));
    Microsoft::read(&dir.join("microsoft.json")).or_else(inside)
}

/// The thread that keeps the accounts the same as Gmail. Only this one writes to the disk.
fn ask_gmail(dir: &Path, words: Arc<Words>, gmail: &Gmail) {
    // A trial that needs keys has them in a file.
    let trial = crate::option("--keys");
    let keys = match &trial {
        Some(file) => Some(std::fs::read(file).ok().and_then(|keys| serde_json::from_slice(&keys).ok()).unwrap_or_default()),
        // Without a window nobody knows where a question would come from.
        None => net::keys(!quiet::on()),
    };
    let locked = Arc::new(AtomicBool::new(keys.is_none()));
    if keys.is_none() {
        wait_for_keys(gmail.events.clone(), locked.clone());
    }
    let ask = gmail.ask.clone();
    // Nobody has to sign in again because the Mac is locked.
    let tell = move |tell| if !(matches!(tell, Tell::SignIn(_)) && locked.load(Ordering::Relaxed)) { drop(ask.send(Ask::Tell(tell))) };
    let around = Around { send: Box::new(net::sender()), tell: Box::new(tell), keep: Box::new(move |keys| trial.is_some() || net::keep(keys)), trust: net::trusts, microsoft: microsoft(dir), dir: dir.to_path_buf(), read: Some(crate::inside::read_later) };
    let store = Store::open(&dir.join("mail.db")).expect("it was open a moment ago");
    Worker::new(store, words, google(dir), keys.unwrap_or_default(), around, gmail.events.clone()).expect("the accounts can be read").run(&gmail.come);
}

/// The person wants macOS to unlock the sign-in now, with its question if need be.
static UNLOCK: Mutex<Option<Sender<()>>> = Mutex::new(None);

pub fn unlock() {
    if let Some(unlock) = &*UNLOCK.lock().unwrap_or_else(PoisonError::into_inner) {
        _ = unlock.send(());
    }
}

/// Tries by itself until macOS gives the keys, and says so in the window only when that takes longer. The mail on this Mac can be read meanwhile, and
/// what the person does with it goes out later.
fn wait_for_keys(events: Sender<Event>, locked: Arc<AtomicBool>) {
    let (unlock, wanted) = channel();
    *UNLOCK.lock().unwrap_or_else(PoisonError::into_inner) = Some(unlock);
    std::thread::spawn(move || {
        for n in 0_u32.. {
            let asks = wanted.recv_timeout(Duration::from_secs(if n < 5 { 2 } else { 10 })).is_ok();
            if let Some(keys) = net::keys(asks) {
                locked.store(false, Ordering::Relaxed);
                _ = events.send(Event::Unlocked(keys));
                return;
            }
            if n >= 4 {
                DispatchQueue::main().exec_async(move || crate::is_locked(asks));
            }
        }
    });
}

fn tell_window() {
    DispatchQueue::main().exec_async(crate::take_answers);
}

