//! The window's side of the engine. Lists and searches are worked out on a thread of their own, so typing and scrolling never wait for
//! them. The texts of the few mails on the screen are read directly, which takes a tenth of a millisecond.
use std::cell::Cell;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use dispatch2::DispatchQueue;
use engine::heights::Heights;
use engine::index::{Row, SENT, UNREAD};
use engine::people::addresses;
use engine::place::Folder;
use engine::query::{Context, marks, search};
use engine::store::{Account, Store};
use engine::when;
use engine::words::Words;

/// Where the person is: a folder of one account or of all of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub account: Option<u16>,
    pub folder: Folder,
}

pub enum Ask {
    /// The conversations of a place, or those that fit the text.
    List { number: u64, place: Place, text: String },
    /// The numbers in the sidebar, with those of the folders of the open account.
    Counts { open: Option<u16> },
}

#[derive(Default)]
pub struct Found {
    pub number: u64,
    pub rows: Vec<Row>,
    pub heights: Heights,
    pub marks: Vec<String>,
    /// How long the engine took, in milliseconds.
    pub took: f64,
}

pub enum Answer {
    List(Found),
    /// Unread conversations of each account, and the numbers of the folders of the open one.
    Counts { unread: Vec<u32>, open: Vec<u32> },
}

pub struct Mails {
    pub accounts: Vec<Account>,
    store: Store,
    ask: Sender<Ask>,
    answers: Receiver<Answer>,
    /// The latest question about a list. Answers to older ones are dropped.
    number: Cell<u64>,
}

/// What the list shows of a conversation.
pub struct Line {
    pub from: String,
    pub count: String,
    pub subject: String,
    pub preview: String,
    pub time: String,
    pub unread: bool,
    pub color: u32,
    pub disc: (u32, u32),
    pub files: Vec<String>,
}

/// The top of an open mail.
pub struct Opened {
    pub from: String,
    pub subject: String,
    pub time: String,
    pub disc: (u32, u32),
    pub body: String,
}

/// The top colours of the round pictures with an initial, and the lower ones.
const DISCS: [(u32, u32); 6] =
    [(0xb84cf7, 0x5856d6), (0xff9f5a, 0xf2604b), (0x5ad1c8, 0x2a8fd0), (0xff7eb0, 0xc94fd0), (0x8fd16a, 0x36a372), (0x6fb7ff, 0x3f6ee8)];

impl Mails {
    /// Opens the mail in `dir` and starts working out the first list at once.
    pub fn open(dir: PathBuf, first: Place) -> Result<Self, Box<dyn Error>> {
        std::fs::create_dir_all(&dir)?;
        let store = Store::open(&dir.join("mail.db"))?;
        let accounts = store.accounts()?;
        let (ask, asked) = channel();
        let (answer, answers) = channel();
        ask.send(Ask::List { number: 0, place: first, text: String::new() })?;
        ask.send(Ask::Counts { open: None })?;
        std::thread::Builder::new().name("engine".into())
            // shortcut: a disk error ends the program. Show it in the window once mail is fetched and written here.
            .spawn(move || work(&dir, &asked, &answer).expect("the mail on this Mac can be read"))?;
        Ok(Self { accounts, store, ask, answers, number: Cell::new(0) })
    }

    /// Returns at once. The answer comes through `answered`.
    pub fn list(&self, place: Place, text: &str) {
        self.number.set(self.number.get() + 1);
        self.send(Ask::List { number: self.number.get(), place, text: text.into() });
    }

    pub fn counts(&self, open: Option<u16>) {
        self.send(Ask::Counts { open });
    }

    fn send(&self, ask: Ask) {
        self.ask.send(ask).expect("the engine runs as long as the program");
    }

    /// The next answer that still matters. Waits for it up to `wait`.
    pub fn answered(&self, wait: Duration) -> Option<Answer> {
        loop {
            match self.answers.recv_timeout(wait).ok()? {
                Answer::List(found) if found.number != self.number.get() => {}
                answer => return Some(answer),
            }
        }
    }

    pub fn line(&self, row: Row) -> Line {
        let head = self.store.head(row.mail).unwrap_or_default();
        let about = self.store.mail(row.mail).ok();
        let account = about.as_ref().and_then(|mail| self.accounts.iter().find(|a| a.id == mail.account));
        let (from, disc) = sender(&head.from);
        Line {
            from: if about.as_ref().is_some_and(|mail| mail.flags & SENT != 0) { "Me".into() } else { from },
            count: if row.count > 1 { format!("({})", row.count) } else { String::new() },
            subject: if head.subject.is_empty() { "(No Subject)".into() } else { head.subject },
            preview: head.preview,
            time: about.map(|mail| when::in_list(mail.date, when::now())).unwrap_or_default(),
            unread: row.flags & UNREAD != 0,
            color: account.map_or(0xb0bec5, |a| a.color),
            disc,
            files: head.files.lines().map(Into::into).collect(),
        }
    }

    pub fn mail(&self, mail: u32) -> Opened {
        let head = self.store.head(mail).unwrap_or_default();
        let (from, disc) = sender(&head.from);
        let time = self.store.mail(mail).map(|mail| when::in_mail(mail.date, when::now())).unwrap_or_default();
        Opened { from, subject: head.subject, time, disc, body: self.store.body(mail).ok().flatten().unwrap_or_default() }
    }
}

/// The name to show and the colours of the round picture, which stay the same for an address.
fn sender(line: &str) -> (String, (u32, u32)) {
    let (name, address) = addresses(line).into_iter().next().unwrap_or_else(|| (line.into(), line.into()));
    let sum = address.bytes().fold(0_usize, |sum, b| sum.wrapping_mul(31).wrapping_add(b.into()));
    (if name.is_empty() { address } else { name }, DISCS[sum % DISCS.len()])
}

/// The thread of the engine. While a person types, only the last question gets an answer.
fn work(dir: &Path, asked: &Receiver<Ask>, answer: &Sender<Answer>) -> Result<(), Box<dyn Error>> {
    let mut store = Store::open(&dir.join("mail.db"))?;
    let mut index = store.load()?;
    let mut words = None;
    while let Ok(first) = asked.recv() {
        let (mut list, mut counts) = (None, None);
        for ask in std::iter::once(first).chain(asked.try_iter()) {
            match ask {
                Ask::List { .. } => list = Some(ask),
                Ask::Counts { open } => counts = Some(open),
            }
        }
        let today = when::midnight(when::now(), 0);
        if let Some(Ask::List { number, place, text }) = list {
            let since = Instant::now();
            let context = Context {
                now: when::now(), offset: when::offset(when::now()), account: place.account,
                place: &|name| Folder::named(name).map(|folder| folder.filter(place.account, today)),
            };
            let rows = if text.is_empty() { None } else { search(&text, &mut index, open_words(&mut words, &mut store, dir)?, &context) };
            let marks = marks(&text, &context);
            let rows = rows.unwrap_or_else(|| index.place(&place.folder.filter(place.account, today)));
            let heights = Heights::new(&rows);
            answer.send(Answer::List(Found { number, rows, heights, marks, took: since.elapsed().as_secs_f64() * 1000.0 }))?;
            tell_window();
        }
        if let Some(open) = counts {
            let mut number = |folder: Folder| folder.count(&index.place(&folder.filter(open, today)));
            let open = if open.is_some() { Folder::LISTED.map(&mut number).to_vec() } else { vec![] };
            answer.send(Answer::Counts { unread: index.unread(), open })?;
            tell_window();
        }
        // The first list is out. Now there is time to get the search ready.
        open_words(&mut words, &mut store, dir)?;
    }
    Ok(())
}

/// The word index, with the mails in it that came last time but were not written to its files yet.
fn open_words<'a>(words: &'a mut Option<Words>, store: &mut Store, dir: &Path) -> Result<&'a Words, Box<dyn Error>> {
    if words.is_none() {
        let opened = Words::open(&dir.join("words"))?;
        let mut after = 0;
        while store.feed(&opened, &mut after, 1000)? > 0 {
            if opened.is_full() {
                store.fed(&opened.flush()?)?;
            }
        }
        *words = Some(opened);
    }
    Ok(words.as_ref().expect("opened above"))
}

fn tell_window() {
    DispatchQueue::main().exec_async(|| crate::with_window(crate::Window::take_answers));
}

/// Everything in the Inboxes of all accounts, which is where the window starts.
pub const START: Place = Place { account: None, folder: Folder::Inbox };

/// The heading over the list.
pub fn title(place: Place) -> &'static str {
    if place == START { "All Inboxes" } else { place.folder.name() }
}
