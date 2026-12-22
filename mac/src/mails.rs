//! The window's side of the engine. Lists and searches are worked out on a thread of their own, so typing and scrolling never wait for
//! them. The texts of the few mails on the screen are read directly, which takes a tenth of a millisecond.
use std::cell::Cell;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use dispatch2::DispatchQueue;
use engine::first;
use engine::heights::Heights;
use engine::index::Row;
use engine::line::{Line, line};
use engine::names::{picture, shown};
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
    /// The numbers in the sidebar, with those of the folders of the open account.
    Counts { open: Option<u16> },
}

#[derive(Default)]
pub struct Found {
    pub number: u64,
    pub place: Place,
    pub rows: Vec<Row>,
    pub heights: Heights,
    pub marks: Vec<String>,
    /// How long the engine took, in milliseconds.
    pub took: f64,
}

pub enum Answer {
    List(Found),
    Counts(Counts),
}

/// The numbers in the sidebar.
#[derive(Default)]
pub struct Counts {
    /// Unread conversations in the Inbox of each account.
    pub unread: Vec<u32>,
    /// For the folders that gather all accounts, and for the folders of the open account.
    pub gathered: Vec<u32>,
    pub open: Vec<u32>,
}

pub struct Mails {
    pub accounts: Vec<Account>,
    store: Store,
    ask: Sender<Ask>,
    answers: Receiver<Answer>,
    /// The latest question about a list. Answers to older ones are dropped.
    number: Cell<u64>,
    /// What the first list looked like when the program last ran.
    first: Cell<Option<(Found, Counts)>>,
}

/// The top of an open mail.
pub struct Opened {
    pub from: String,
    pub subject: String,
    pub time: String,
    pub letter: String,
    pub disc: (u32, u32),
    pub body: String,
}

impl Mails {
    /// Opens the mail in `dir` and starts working out the first list at once.
    pub fn open(dir: PathBuf, first: Place) -> Result<Self, Box<dyn Error>> {
        std::fs::create_dir_all(&dir)?;
        let store = Store::open(&dir.join("mail.db"))?;
        let accounts = store.accounts()?;
        let kept = first::read(&dir.join(FIRST)).map(|(rows, mut counts)| {
            let unread = counts.split_off(counts.len().min(Folder::GATHERED.len()));
            (Found { heights: Heights::new(&rows), rows, ..Found::default() }, Counts { unread, gathered: counts, open: vec![] })
        });
        let (ask, asked) = channel();
        let (answer, answers) = channel();
        ask.send(Ask::List { number: 0, place: first, text: String::new() })?;
        ask.send(Ask::Counts { open: None })?;
        std::thread::Builder::new().name("engine".into())
            // shortcut: a disk error ends the program. Show it in the window once mail is fetched and written here.
            .spawn(move || work(&dir, &asked, &answer).expect("the mail on this Mac can be read"))?;
        Ok(Self { accounts, store, ask, answers, number: Cell::new(0), first: Cell::new(kept) })
    }

    pub fn first(&self) -> Option<(Found, Counts)> {
        self.first.take()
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
        line(row, &self.store.conversation(row.mail).unwrap_or_default(), &self.accounts)
    }

    pub fn color(&self, account: u16) -> u32 {
        self.accounts.iter().find(|own| own.id == account).map_or(0xb0bec5, |own| own.color)
    }

    pub fn mail(&self, mail: u32) -> Opened {
        let head = self.store.head(mail).unwrap_or_default();
        let about = self.store.mail(mail).ok();
        let (name, address) = addresses(&head.from).into_iter().next().unwrap_or_default();
        let (letter, disc) = picture(&name, &address);
        Opened {
            from: shown(&name, &address, false, about.as_ref().map_or(u16::MAX, |mail| mail.account), &self.accounts),
            subject: head.subject,
            time: about.map(|mail| when::in_mail(mail.date, when::now())).unwrap_or_default(),
            letter,
            disc,
            body: self.store.body(mail).ok().flatten().unwrap_or_default(),
        }
    }
}

/// The file with the top of the first list.
const FIRST: &str = "first";

/// The thread of the engine. While a person types, only the last question gets an answer.
fn work(dir: &Path, asked: &Receiver<Ask>, answer: &Sender<Answer>) -> Result<(), Box<dyn Error>> {
    let mut store = Store::open(&dir.join("mail.db"))?;
    let mut index = store.load()?;
    let mut words = None;
    let mut top = vec![];
    while let Ok(next) = asked.recv() {
        let (mut list, mut counts) = (None, None);
        for ask in std::iter::once(next).chain(asked.try_iter()) {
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
            if place == START && text.is_empty() {
                top = rows[..rows.len().min(100)].to_vec();
            }
            let heights = Heights::new(&rows);
            answer.send(Answer::List(Found { number, place, rows, heights, marks, took: since.elapsed().as_secs_f64() * 1000.0 }))?;
            tell_window();
        }
        if let Some(open) = counts {
            let mut number = |account, folder: Folder| folder.count(&index.place(&folder.filter(account, today)));
            let open = if open.is_some() { Folder::LISTED.map(|folder| number(open, folder)).to_vec() } else { vec![] };
            let gathered = Folder::GATHERED.map(|folder| number(None, folder)).to_vec();
            let unread = index.unread();
            first::save(&dir.join(FIRST), &top, &[&gathered[..], &unread].concat())?;
            answer.send(Answer::Counts(Counts { unread, gathered, open }))?;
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

/// The heading over the list.
pub fn title(place: Place) -> &'static str {
    if place == START { "All Inboxes" } else { place.folder.name() }
}
