//! A mail window for the Mac in one native program.
mod bar;
mod blank;
mod bulk;
mod button;
mod capsule;
mod composer;
mod crowd;
mod deed;
mod demo;
mod drafts;
mod draw;
mod editor;
mod faces;
mod files;
mod find;
mod fold;
mod foot;
mod forms;
mod glass;
mod header;
mod icons;
mod import;
mod inside;
mod keys;
mod leaving;
mod list;
mod login;
mod measure;
mod mails;
mod marks;
mod moment;
mod net;
mod notes;
mod moving;
mod names;
mod notify;
mod gallery;
mod letters;
mod pages;
mod panes;
mod paper;
mod picker;
mod pictures;
mod place;
mod prefs;
mod preview;
mod print;
mod quiet;
mod scenes;
mod web;
mod reader;
mod settings;
mod sidebar;
mod source;
mod stack;
mod strip;
mod subs;
mod tile;
mod tiles;
mod toast;
mod touch;
mod tray;
mod tour;
mod update;
mod visit;
mod welcome;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use block2::{Block, RcBlock};
use dispatch2::{DispatchQueue, DispatchTime, MainThreadBound};
use engine::imap::find::{MICROSOFT, MICROSOFT_IMAP, Why};
use engine::microsoft::Way;
use engine::changes::Action;
use engine::place::Folder;
use engine::worker::{Doing, Event};
use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, Message, class, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSApplicationTerminateReply, NSApplicationDidHideNotification, NSApplicationDidUnhideNotification, NSAutoresizingMaskOptions as Fit, NSBackingStoreType, NSEvent, NSEventModifierFlags as Held, NSLayoutConstraint, NSMenu,
    NSMenuItem, NSModalResponse, NSRunningApplication, NSScreen, NSSystemColorsDidChangeNotification, NSText, NSTextField, NSView, NSViewController, NSWindow, NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification, NSWindowDidChangeOcclusionStateNotification, NSWindowDidDeminiaturizeNotification,
    NSWindowDidMiniaturizeNotification, NSWindowOcclusionState, NSWindowStyleMask, NSWindowWillCloseNotification, NSWorkspace, NSWorkspaceDidActivateApplicationNotification, NSWorkspaceDidWakeNotification,
};
use objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, NSRunLoop, NSString, NSURL, NSUserDefaults, ns_string};

use crate::draw::rect;
use crate::header::Header;
use crate::list::{List, Shown};
use crate::mails::{Answer, Found, Mails, Place, START};
use crate::reader::Reader;
use crate::sidebar::Places;

pub struct Window {
    pub window: Retained<NSWindow>,
    pub header: Retained<Header>,
    pub places: Retained<Places>,
    pub list: Retained<List>,
    pub reader: Rc<Reader>,
    panes: panes::Panes,
    /// Where the person is, or was before they started to search.
    place: Cell<Place>,
    /// The conversation to open as soon as the list with it is there.
    wanted: RefCell<Vec<u32>>,
    /// The same after a search, without moving the list more than needed.
    back: RefCell<Vec<u32>>,
    searches: Cell<u64>,
    /// What was open when the person started to search. `None` while there is no search.
    before: Cell<Option<Option<u32>>>,
    /// The person is putting a conversation away, so the next one may open.
    acting: Cell<bool>,
    /// Gmail is not asked yet about what was typed last.
    asking: Cell<bool>,
    /// The list has been read at least once.
    known: Cell<bool>,
    foot: foot::Foot,
}

impl Window {
    pub fn place(&self) -> Place {
        self.place.get()
    }

    /// What we draw ourselves: the places, the list and the mail. The toolbar and what lies behind the places belong to macOS.
    fn grounds(&self) -> Vec<Retained<NSView>> {
        [&**self.places as &NSView, &self.list, &self.reader.scroll].into_iter().filter_map(ground).collect()
    }

    /// The small line under the name of the place says how much of it is unread and what goes on. In a search it says how far that is.
    fn tell(&self) {
        let doing = DOING.get();
        // Where nothing stands beside the list, nobody else says how many are picked.
        let picked = if panes::kind() == panes::Kind::Off { self.list.meant().len() } else { 0 };
        if picked > 1 {
            return self.header.tell(&format!("{} selected", grouped(picked as u64)));
        }
        if !self.header.typed().trim().is_empty() {
            return self.header.tell(&if doing.offline {
                "Offline, so only mail on this Mac is searched".into()
            } else if doing.searching || self.asking.get() {
                "Searching older mail\u{2026}".into()
            } else {
                let alike = self.list.alike();
                let similar = format!("{} similar", grouped(alike as u64));
                match self.list.len() - alike {
                    0 if alike > 0 => similar,
                    n => {
                        let results = if n == 1 { "1 result".into() } else { format!("{} results", grouped(n as u64)) };
                        if alike > 0 { format!("{results}, {similar}") } else { results }
                    }
                }
            });
        }
        let unread = self.places.number(self.place()).filter(|n| *n > 0).map(|n| format!("{} unread", grouped(n.into())));
        let state = if doing.offline {
            Some("Offline".to_string())
        } else if doing.bringing > 0 {
            Some(format!("Importing mail, {} of {}", grouped(doing.brought), grouped(doing.bringing)))
        } else if is_coming(doing) && self.list.len() == 0 {
            // Older mail comes in for hours, and nobody has to watch that. Settings tells how far it is.
            Some("Getting your mail".into())
        } else if doing.checking {
            Some("Checking for mail\u{2026}".into())
        } else {
            CHECKED.get().then(|| "Updated just now".into())
        };
        self.header.tell(&unread.into_iter().chain(state).collect::<Vec<_>>().join(" \u{b7} "));
    }

    /// Why the list has nothing in it, when it has nothing.
    fn empty(&self) -> Option<blank::What> {
        use blank::What::{Coming, Nothing};
        if self.list.len() > 0 || !self.known.get() {
            return None;
        }
        let (doing, place, typed) = (DOING.get(), self.place(), self.header.typed());
        let nothing = |icon, title: &str, text: &str| Some(Nothing(icon, title.into(), text.into()));
        let typed = typed.trim();
        if !typed.is_empty() {
            let short: String = typed.chars().take(40).collect();
            return if doing.offline {
                nothing(|i| &i.search, &format!("No Results for \u{201c}{short}\u{201d}"), "This Mac is offline. Older mail that is not on this Mac is searched when it is online again.")
            } else if doing.searching || self.asking.get() {
                nothing(|i| &i.search, "Searching Older Mail\u{2026}", "Nothing on this Mac fits. The older mail of your account is being searched now.")
            } else {
                nothing(|i| &i.search, &format!("No Results for \u{201c}{short}\u{201d}"), "Check the spelling, or try a name, an address or a word from the subject.")
            };
        }
        if is_coming(doing) {
            return if doing.offline {
                nothing(|i| &i.email, "Waiting for the Internet", "This Mac is offline. Your mail comes as soon as it is online again.")
            } else if place.folder == Folder::Inbox {
                Some(Coming)
            } else {
                nothing(|i| &i.email, "Nothing Here Yet", "Mailwoot is still getting your mail.")
            };
        }
        let gmail = is_gmail(place.account);
        match place.folder {
            Folder::Inbox => nothing(|i| &i.inbox, "Your Inbox Is Empty", "New mail shows up here by itself."),
            Folder::Today => nothing(|i| &i.today, "No Mail Today", "Mail that comes in today shows up here."),
            Folder::Unread => nothing(|i| &i.read, "No Unread Mail", "You have read everything."),
            Folder::Flagged => nothing(|i| &i.flag, "No Flagged Mail", "Flag a message to find it here again."),
            Folder::Pinned => nothing(|i| &i.pin, "No Pinned Mail", "A pinned conversation stays at the top of its Inbox and is listed here."),
            Folder::Snoozed => nothing(|i| &i.snoozed, "No Snoozed Mail", "A snoozed conversation waits here and returns to the Inbox at the time you choose."),
            Folder::Drafts => nothing(|i| &i.drafts, "No Drafts", "A message that you start stays here until you send it, and a scheduled one until it leaves."),
            Folder::Spam => nothing(|i| &i.spam, "No Spam", if gmail { "Gmail deletes mail in Spam after 30 days." } else { "Your mail service deletes mail in Spam after some time." }),
            Folder::Trash => nothing(|i| &i.trash, "Trash Is Empty", if gmail { "Gmail deletes mail in Trash after 30 days." } else { "Your mail service deletes mail in Trash after some time." }),
            Folder::Sent => nothing(|i| &i.sent, "No Sent Mail", "Mail that you send is listed here."),
            Folder::Subscriptions => nothing(|i| &i.lists, "No Subscriptions", "Mail that you can unsubscribe from is listed here. It stays in your Inbox as well."),
            Folder::Label(_) => nothing(|i| &i.email, "No Mail with This Label", "Drag a message onto the label, or choose Labels in its menu."),
        }
    }

    /// Brings the small line and the empty list up to date.
    fn settle(&self) {
        self.tell();
        blank::show(&self.list, self.empty());
        subs::settle();
        self.recall();
    }

    /// Mail that did not leave stands at the foot of the sidebar, also when Mailwoot was closed in between.
    fn recall(&self) {
        let mut all = vec![];
        with_mails(|mails| all = mails.unsent());
        self.foot.unsent(all);
    }

    pub fn go(&self, place: Place) {
        self.uncover();
        self.place.set(place);
        self.before.set(None);
        self.header.write("");
        with_mails(|mails| {
            self.header.name(&mails.title(place));
            mails.list(place, "");
        });
        self.tell();
        self.at_once();
    }

    /// Most lists are there in a millisecond. Whoever waits for them in the same turn draws the window once and not twice.
    fn at_once(&self) {
        let mut found = None;
        with_mails(|mails| found = mails.list_within(Duration::from_millis(6)));
        found.into_iter().for_each(|found| self.listed(found));
    }

    /// Shows what fits the text. Without a text the place from before comes back.
    pub fn search(&self, text: &str) {
        let place = self.place.get();
        if text.trim().is_empty() {
            // What is open in the results, or else what was open before them, stays chosen in the list.
            let open = self.before.take().and_then(|before| self.reader.opened().or(before));
            with_mails(|mails| {
                self.header.name(&mails.title(place));
                if let Some((_, all)) = open.and_then(|mail| mails.conversation(mail)) {
                    *self.back.borrow_mut() = all;
                }
            });
        } else {
            if self.before.get().is_none() {
                self.before.set(Some(self.reader.opened()));
            }
            self.uncover();
            self.back.take();
            let named = text.split_once("in:").map(|(_, rest)| rest.trim_start().trim_start_matches('"'));
            let named = named.map_or("", |rest| rest.split(['"', ' ', ')']).next().unwrap_or_default());
            let mut scope = if named.is_empty() { "All Mail".to_string() } else { named.to_string() };
            if let (true, Some(account)) = (named.is_empty(), place.account) {
                with_mails(|mails| if let Some(own) = mails.accounts.borrow().iter().find(|own| own.id == account) { scope.clone_from(&own.name) });
            }
            self.header.name(&format!("Results in {scope}"));
        }
        self.asking.set(!text.trim().is_empty());
        self.tell();
        let text = text.trim().to_string();
        with_mails(|mails| mails.list(place, &text));
        // What is on this Mac shows at once. Gmail is asked about the rest when the person stops typing for a moment.
        let number = self.searches.get() + 1;
        self.searches.set(number);
        let ask = move || with_window(|w| {
            if w.searches.get() == number {
                // Until the engine says how far it is, the search counts as going on.
                if w.asking.replace(false) {
                    DOING.set(Doing { searching: true, ..DOING.get() });
                }
                with_mails(|mails| mails.tell(Event::Search(text.clone(), place.account)));
            }
        });
        let _ = DispatchQueue::main().after(DispatchTime::try_from(Duration::from_millis(300)).expect("a moment fits"), ask);
        self.at_once();
    }

    fn open(&self, n: usize) {
        self.list.show_from(n);
        self.list.choose(n);
    }

    /// The person wants to see another list, so no mail may lie over it.
    fn uncover(&self) {
        if panes::kind() == panes::Kind::Off && self.reader.opened().is_some() {
            self.reader.close(None);
        }
    }

    /// Closes a mail that lies over the list. Says whether there was one.
    pub fn back_to_list(&self) -> bool {
        let over = panes::kind() == panes::Kind::Off && self.reader.opened().is_some();
        if over {
            self.reader.close(None);
            self.list.back();
            subs::settle();
        }
        over
    }

    /// The list is out of sight while something lies over it, or it would show through where that has nothing drawn yet. The keys stay with it.
    pub fn veil(&self) {
        let covered = self.panes.kind() == panes::Kind::Off && (self.reader.opened().is_some() || subs::view().is_some_and(|page| !page.isHidden()));
        let light = if covered { 0.0 } else { 1.0 };
        if let Some(scroll) = self.list.enclosingScrollView().filter(|scroll| scroll.alphaValue() != light) {
            scroll.setAlphaValue(light);
            // SAFETY: every view knows this, and it takes a truth value.
            unsafe {
                let () = msg_send![&scroll, setAccessibilityHidden: covered];
            }
        }
    }

    /// Hangs the panes where the settings want them, and shows them as large as they say. Says whether they stand somewhere else now.
    fn arrange(&self) -> bool {
        let page = subs::view();
        let mut of_mail: Vec<&NSView> = vec![&self.reader.scroll];
        of_mail.extend(page.as_deref());
        if panes::kind() != self.panes.kind() {
            // What stands over the mail for a moment belongs to the place where the mail was.
            self.list.clear();
            self.reader.stop_seeking();
        }
        panes::hold(&self.window);
        if let Some(by) = self.list.enclosingScrollView().map(|scroll| panes::zoom() / scroll.magnification()).filter(|by| (by - 1.0).abs() > 0.001) {
            self.panes.stretch(by);
        }
        let moved = self.panes.fit(&of_mail);
        if moved {
            self.reader.stand();
        }
        [self.places.enclosingScrollView(), self.list.enclosingScrollView()].into_iter().flatten().for_each(|scroll| panes::enlarge(&scroll));
        reader::all().iter().for_each(|reader| panes::enlarge(&reader.scroll));
        composer::enlarge();
        subs::enlarge();
        if moved {
            // Whoever looks now what is in sight sees the panes as they are, and not as they were.
            self.window.layoutIfNeeded();
        }
        moved
    }

    /// Brings the window up, with the conversation of a mail if there is one to open.
    fn come_up(&self, mail: Option<u32>) {
        let mut conversation = None;
        with_mails(|mails| conversation = mail.and_then(|mail| mails.conversation(mail)));
        let Some((account, mails)) = conversation else { return };
        if let Some(n) = self.list.find(&mails) {
            self.open(n);
        } else {
            *self.wanted.borrow_mut() = mails;
            self.places.choose(Place { account: Some(account), ..START });
        }
    }

    /// Where the person is and what they read, for the program that takes the place of this one.
    pub fn spot(&self) -> String {
        let place = self.place.get();
        format!("{} {} {:?}", place.account.map_or("-".into(), |account| account.to_string()), self.reader.opened().map_or("-".into(), |mail| mail.to_string()), place.folder)
    }

    /// Goes to where the person was in the program before this one.
    fn come_back(&self, spot: &str) {
        let mut words = spot.splitn(3, ' ');
        let (account, mail) = (words.next().and_then(|word| word.parse().ok()), words.next().and_then(|word| word.parse().ok()));
        let Some(folder) = words.next().and_then(Folder::read) else { return };
        let mut wanted = vec![];
        with_mails(|mails| wanted = mail.and_then(|mail| mails.conversation(mail)).map(|(_, all)| all).unwrap_or_default());
        let place = Place { account, folder };
        if place == self.place.get() && let Some(n) = self.list.find(&wanted) {
            return self.open(n);
        }
        // The list that comes next has it.
        *self.wanted.borrow_mut() = wanted;
        if place != self.place.get() {
            self.places.choose(place);
        }
    }

    /// Does something with the conversations of these mails. The list shows it at once, and Gmail soon after.
    pub fn act(&self, mails: &[u32], action: Action) {
        self.acting.set(true);
        with_mails(|all| all.act(mails, action));
        if matches!(action, Action::Archive | Action::Trash | Action::Spam | Action::Move(..) | Action::Snooze(_)) {
            reader::gone(mails);
        }
    }

    /// Hangs on the window while mail keeps coming. macOS shows several one after the other.
    fn alert(&self, title: &str, text: &str, again: Option<(&str, fn())>) {
        // Its animation held up the first picture for half a second in every trial.
        if measure::on() {
            return eprintln!("{title}: {text}");
        }
        let alert = NSAlert::new(self.window.mtm());
        alert.window().setPreventsApplicationTerminationWhenModal(false);
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(text));
        if let Some((again, _)) = again {
            alert.addButtonWithTitle(&NSString::from_str(again));
            alert.addButtonWithTitle(&NSString::from_str("Cancel"));
        }
        let again = again.map(|(_, then)| then);
        let chosen = RcBlock::new(move |button: NSModalResponse| {
            if let Some(then) = again.filter(|_| button == NSAlertFirstButtonReturn) {
                then();
            }
        });
        alert.beginSheetModalForWindow_completionHandler(&self.window, Some(&chosen));
    }

    fn listed(&self, found: Found) {
        measure::lap("until the answer");
        let took = found.took;
        self.known.set(true);
        let next = self.acting.take() && settings::with(|settings| settings.action_after_remove != "return");
        match measure::part("list shown", || self.list.show(found)) {
            Shown::Same => reader::all().iter().for_each(|reader| reader.relabel()),
            Shown::Gone(n) if next && self.list.len() > 0 => {
                let before = settings::with(|settings| settings.action_after_remove == "previous");
                self.list.go(n.saturating_sub(before.into()).min(self.list.len() - 1));
            }
            Shown::Gone(_) | Shown::Other => measure::part("mail closed", || self.reader.close(self.list.mail(0))),
        }
        measure::listed(took);
        if let Some(n) = self.list.find(&self.wanted.take()) {
            self.open(n);
        } else if let Some(n) = self.list.find(&self.back.take()) {
            self.list.reveal(n);
            self.list.choose(n);
        }
        self.settle();
    }
}

thread_local! {
    /// What the engine said last about its work.
    static DOING: Cell<Doing> = const { Cell::new(Doing { offline: false, checking: false, searching: false, left: 0, here: 0, listing: false, brought: 0, bringing: 0 }) };
    /// The person asked for new mail, and it was all here a moment ago.
    static CHECKED: Cell<bool> = const { Cell::new(false) };
    /// Accounts that get no mail until the person signs in again.
    static LOST: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
    /// The person is asked about one of them now, or wanted to do it later.
    static ASKED: Cell<bool> = const { Cell::new(false) };
    /// Whether each mail had a row of its own when the list was last asked for.
    static APART: Cell<bool> = const { Cell::new(false) };
    /// The program ends and starts again.
    static RESTARTS: Cell<bool> = const { Cell::new(false) };
}

/// Whether so much is still to come that the person should know. A few mails are here before anybody has read about them.
fn is_coming(doing: Doing) -> bool {
    doing.listing || doing.left > 50
}

/// How much of the mail is here, as long as older mail still comes in.
fn still_coming() -> Option<String> {
    let doing = DOING.get();
    let here = grouped(doing.here);
    is_coming(doing).then(|| {
        let far = if doing.listing { format!("{here} messages are on this Mac so far.") } else { format!("{here} of {} messages are on this Mac.", grouped(doing.here + doing.left)) };
        format!("{far} The rest comes in the background, newest first. Search finds all of it now, and the text of mail older than 90 days comes when you open it.")
    })
}

/// The number as Americans write it, 52,000.
fn grouped(n: u64) -> String {
    let plain = n.to_string();
    let mut text = String::new();
    for (at, digit) in plain.chars().enumerate() {
        if at > 0 && (plain.len() - at) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn is_doing(doing: Doing) {
    let before = DOING.replace(doing);
    if before.checking && !doing.checking && !doing.offline {
        CHECKED.set(true);
        later(4_000, || {
            CHECKED.set(false);
            with_window(Window::tell);
        });
    }
    with_window(Window::settle);
    if before.offline && !doing.offline {
        reader::all().iter().for_each(|reader| reader.fetch_again());
        leaving::go();
    }
}

pub fn recall() {
    with_window(Window::recall);
}

/// A mail did not leave, and the window in which it was written is gone. The person hears it wherever they are now.
fn not_sent(marker: &str, why: &str) {
    let mut one = None;
    with_mails(|mails| one = mails.unsent().into_iter().find(|one| one.marker == marker));
    let mut there = false;
    with_window(|w| there = w.window.isVisible());
    let (to, subject) = one.map(|one| (one.to, one.subject)).unwrap_or_default();
    if !there {
        return notify::unsent(&to, &subject);
    }
    let (title, why) = composer::reason(false, why);
    let about = if to.is_empty() { String::new() } else { format!("It was for {to}. ") };
    say(title, &format!("{about}{why} Open it with the button at the foot of the sidebar to send it again."), None);
}

/// Does this on the main thread after so many milliseconds.
pub fn later(wait: u64, then: impl FnOnce() + Send + 'static) {
    let _ = DispatchQueue::main().after(DispatchTime::try_from(Duration::from_millis(wait)).unwrap_or(DispatchTime::NOW), then);
}

/// Pictures of senders came. `is` tells whether an address is one of them.
pub fn faced(is: &dyn Fn(&str) -> bool) {
    with_window(|w| {
        w.list.faced(is);
        w.places.setNeedsDisplay(true);
    });
    reader::all().iter().for_each(|reader| reader.paper.faced(is));
    subs::faced();
    prefs::faced();
}

pub fn is_offline() -> bool {
    DOING.get().offline
}

pub fn has_accounts() -> bool {
    let mut any = false;
    with_mails(|mails| any = !mails.accounts.borrow().is_empty());
    any
}

/// Lets the person add an account.
pub fn add_account() {
    welcome::open();
}

/// How the service of this address is called.
pub fn service(address: &str) -> String {
    let mut name = String::new();
    with_mails(|mails| name = mails.service(address));
    name
}

/// Whether this account is at Gmail, or all of them.
pub fn is_gmail(account: Option<u16>) -> bool {
    let mut all = true;
    with_mails(|mails| all = mails.accounts.borrow().iter().filter(|own| account.is_none_or(|account| own.id == account)).all(|own| own.service.is_empty()));
    all
}

/// Lets the person sign in again to an account that is here: on the page of Google or Microsoft, or with a password.
pub fn sign_in_to(address: &str) {
    let mut answer = Ok(());
    match &*service(address) {
        "Gmail" => with_mails(|mails| answer = mails.sign_in(Some(address))),
        MICROSOFT => with_mails(|mails| answer = mails.sign_in_microsoft(Way::Graph, Some(address))),
        MICROSOFT_IMAP => with_mails(|mails| answer = mails.sign_in_microsoft(Way::Imap, Some(address))),
        service => {
            ASKED.set(false);
            welcome::again(address, service);
        }
    }
    if let Err(trouble) = answer {
        ASKED.set(false);
        say("Could not sign in", &trouble, None);
    }
}

/// Why no new mail comes for an account that has to sign in again.
pub fn ending(address: &str) -> String {
    match &*service(address) {
        "Gmail" => "Google has ended the connection".into(),
        MICROSOFT | MICROSOFT_IMAP => "Microsoft has ended the connection".into(),
        service => format!("{service} no longer takes the password"),
    }
}

pub fn is_lost(address: &str) -> bool {
    LOST.with_borrow(|lost| lost.iter().any(|one| one == address))
}

/// Asks the person to sign in again to the first account that needs it. The others follow one by one, and not all at once.
fn ask_to_sign_in() {
    let Some(address) = LOST.with_borrow(|lost| lost.first().cloned()) else { return };
    // A question that goes away under the pointer, because a new version takes over, would be worse than one that comes a little later.
    if update::is_deciding() {
        return update::after(Duration::from_millis(500), ask_to_sign_in);
    }
    let mut there = false;
    with_window(|w| there = w.window.isVisible());
    if !there || measure::on() || option("--offer").is_some() || ASKED.replace(true) {
        return;
    }
    let more = match LOST.with_borrow(Vec::len) - 1 {
        0 => String::new(),
        1 => " One more account needs this too.".into(),
        n => format!(" {n} more accounts need this too."),
    };
    let text = format!("{}, so no new mail comes for this account. The mail on this Mac stays.{more}", ending(&address));
    measure::log("asks to sign in again");
    // Whoever chooses Cancel finds the same button in the settings of the account.
    ask(&format!("Sign in to {address} again"), &text, &["Sign In".into()], move |_| sign_in_to(&address));
}

/// This address has a key again, or for the first time.
fn signed_in(address: &str) {
    measure::log("signed in");
    LOST.with_borrow_mut(|lost| lost.retain(|one| one != address));
    ASKED.set(false);
    let mut there = false;
    with_window(|w| there = w.window.isVisible());
    if !welcome::is_first() {
        welcome::done();
    }
    // The person comes from the browser.
    if there {
        bring();
    }
    prefs::renew();
    ask_to_sign_in();
}

/// The mail cannot be read any more.
pub fn unreadable(damaged: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let mut dir = PathBuf::new();
    with_mails(|mails| dir = mails.dir().into());
    if damaged { place::mend(mtm, &dir, false) } else { place::stumbled(mtm) }
    quiet::start_over(false);
}

/// Ends the program after everything is saved, and starts it again with the new version in its place.
pub fn restart() {
    RESTARTS.set(true);
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        // The person has pressed Restart, so nothing that hangs on a window may hold it up.
        app.windows().to_vec().iter().for_each(|window| window.setPreventsApplicationTerminationWhenModal(false));
        app.terminate(None);
    }
}

/// Says something that the person only has to know.
fn tell_person(title: &str, text: &str) {
    ask(title, text, &[], |_| ());
}

/// Takes the mail off this Mac and gets it again, or takes the accounts and settings away too. Nothing at the mail services changes.
pub fn clean(all: bool) {
    if composer::busy() {
        return tell_person("You are still writing a message", "Send it or close its window first, so that nothing you wrote is lost.");
    }
    let mut google = vec![];
    with_mails(|mails| google = mails.accounts.borrow().iter().filter(|own| own.service.is_empty()).map(|own| own.address.clone()).collect());
    let (title, text, button) = if all {
        ("Remove all accounts and settings from this Mac?", "Your mail stays at your mail service. Accounts, settings, signatures, templates and rules go, and so do pins, snoozes and reminders, because they are kept only on this Mac. This cannot be undone.", "Remove All")
    } else {
        ("Get all mail again?", "Mailwoot removes its copy of your mail from this Mac and gets it again from your mail service, which can take hours. Accounts and settings stay. Pins, snoozes and reminders go, because they are kept only on this Mac.", "Get All Mail Again")
    };
    let text = if all && !google.is_empty() {
        format!("{text}\n\nMailwoot also gives up its access at Google, so your Gmail accounts are signed out of Mailwoot on your other Macs too.")
    } else {
        text.to_string()
    };
    ask(title, &text, &[button.into()], move |_| with_mails(|mails| {
        let (dir, google) = (mails.dir().to_path_buf(), google.clone());
        mails.tell(Event::Settled(Box::new(move |good| DispatchQueue::main().exec_async(move || {
            if !good {
                return tell_person("Not everything has reached your mail service yet", "Something you wrote or changed is still waiting on this Mac. Connect to the internet, wait a minute and try again.");
            }
            if !place::clean_next(&dir, all, &[]) {
                return tell_person("Nothing was removed", "macOS did not let Mailwoot write to its folder. Restart this Mac and try again.");
            }
            if !all || google.is_empty() {
                return restart();
            }
            toast::wait("Removing your accounts\u{2026}", 10.0);
            // Whoever comes first, the answers of Google or the end of the wait, starts the program again.
            let is_over = Arc::new(AtomicBool::new(false));
            let end = move |left: Vec<String>| if !is_over.swap(true, Ordering::Relaxed) {
                place::clean_next(&dir, true, &left);
                restart();
            };
            let late = end.clone();
            with_mails(|mails| mails.tell(Event::ForgetAll(Box::new(move |left| DispatchQueue::main().exec_async(move || end(left))))));
            update::after(Duration::from_secs(10), move || late(google));
        }))));
    }));
}

/// Whether the mail links on web pages open here. `None` when the program runs without its app.
pub fn is_default() -> Option<bool> {
    let own = update::bundle()?;
    let link = NSURL::URLWithString(ns_string!("mailto:someone@example.com"))?;
    let app = objc2_app_kit::NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&link);
    Some(app.and_then(|app| app.path()).is_some_and(|path| PathBuf::from(path.to_string()) == own))
}

/// macOS asks the person whether they mean it.
pub fn make_default() {
    let Some(own) = update::bundle() else { return };
    let app = NSURL::fileURLWithPath(&NSString::from_str(&own.to_string_lossy()));
    let done = RcBlock::new(|_: *mut objc2_foundation::NSError| DispatchQueue::main().exec_async(prefs::updated));
    // SAFETY: the method is there since macOS 12, and the types are the ones in Apple's documentation.
    let () = unsafe {
        msg_send![&objc2_app_kit::NSWorkspace::sharedWorkspace(), setDefaultApplicationAtURL: &*app, toOpenURLsWithScheme: ns_string!("mailto"), completionHandler: &*done]
    };
}

/// Marks everything in a place as read, after asking, because that cannot be taken back.
pub fn read_all(place: Place) {
    let mut name = String::new();
    with_mails(|mails| {
        name = mails.title(place);
        if let Some(own) = mails.accounts.borrow().iter().find(|own| Some(own.id) == place.account) {
            name = format!("{name} of {}", own.name);
        }
    });
    ask(&format!("Mark everything in {name} as read?"), "This cannot be undone.", &["Mark All as Read".into()], move |_| with_mails(|mails| mails.read_all(place)));
}

/// Gives the entry for a new version the name that fits now.
pub fn name_update(name: &str) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(menu) = NSApplication::sharedApplication(mtm).mainMenu().and_then(|bar| bar.itemAtIndex(0)).and_then(|item| item.submenu()) else { return };
    if let Some(item) = menu.itemArray().to_vec().iter().find(|item| item.action() == Some(sel!(newVersion:))) {
        item.setTitle(&NSString::from_str(name));
    }
}

/// Something the person has to know, with a button that helps if there is one.
struct Word {
    title: String,
    text: String,
    help: Option<(&'static str, fn())>,
}

/// macOS has not unlocked the sign-in for a while. It is said once in the window, and again when the person has tried it in vain.
fn is_locked(again: bool) {
    thread_local! {
        static SAID: Cell<bool> = const { Cell::new(false) };
    }
    let mut there = false;
    with_window(|w| there = w.window.isVisible());
    if there && (!SAID.replace(true) || again) {
        say("Your accounts are still locked", "macOS has not unlocked your saved sign-in yet, so no new mail comes. Mailwoot keeps trying by itself. The mail on this Mac is safe.", Some(("Unlock", mails::unlock)));
    }
}

/// Tells it now, or as soon as there is a window again. What comes by itself while a new version may take over is told by that one.
fn say(title: &str, text: &str, help: Option<(&'static str, fn())>) {
    if update::is_deciding() {
        let (title, text) = (title.to_string(), text.to_string());
        return update::after(Duration::from_millis(500), move || say(&title, &text, help));
    }
    let mut told = false;
    with_window(|w| {
        w.alert(title, text, help);
        told = true;
    });
    if !told {
        UNTOLD.with_borrow_mut(|all| {
            all.retain(|word| word.title != title);
            all.push(Word { title: title.into(), text: text.into(), help });
        });
    }
}

/// The engine has something. Runs on the main thread soon after, also when there is no window.
pub fn take_answers() {
    while take_answer(Duration::ZERO) {}
}

fn take_answer(wait: Duration) -> bool {
    let mut answer = None;
    with_mails(|mails| answer = mails.answered(wait));
    match answer {
        Some(Answer::List(found)) => with_window(|w| w.listed(found)),
        Some(Answer::Cited(marks, all)) => files::cited(&marks, all),
        Some(Answer::Counts(counts)) => {
            badge(counts.iter().sum());
            // New mail also says more about who is known.
            with_mails(|mails| _ = mails.known());
            with_window(|w| {
                w.places.count(counts);
                w.settle();
            });
        }
        Some(Answer::Senders(senders)) => subs::told(senders),
        Some(Answer::Doing(doing)) => is_doing(doing),
        Some(Answer::Brought(brought)) => import::ended(&brought),
        Some(Answer::Accounts(mut accounts)) => {
            prefs::left(&accounts);
            settings::with(|settings| settings.dress(&mut accounts));
            LOST.with_borrow_mut(|lost| lost.retain(|address| accounts.iter().any(|own| own.address == *address)));
            let none = accounts.is_empty();
            with_mails(|mails| {
                *mails.accounts.borrow_mut() = accounts;
                mails.know();
            });
            // The last one was removed.
            with_window(|w| if none && w.window.isVisible() {
                welcome::open();
                w.window.orderOut(None);
            });
            with_window(|w| w.places.fit());
            // The first account is here: signed in a moment ago, or known from before when its mail has to be fetched again.
            let mut made = false;
            with_window(|_| made = true);
            if !none && (welcome::is_first() || !made && !quiet::on()) {
                // Until the engine has counted, nothing is here and all of it is on its way.
                DOING.set(Doing { listing: true, ..DOING.get() });
                bring();
                // After that, so that one window takes the place of the other.
                welcome::done();
                // The offer comes over the mail, not before it.
                later(400, notify::offer);
            }
            menu();
            prefs::renew();
        }
        Some(Answer::Labels) => {
            with_mails(Mails::forget_labels);
            // The open one may be gone.
            let mut gone = false;
            with_window(|w| if let Place { account: Some(account), folder: engine::place::Folder::Label(label) } = w.place() {
                with_mails(|mails| gone = !mails.labels(account).iter().any(|one| one.0 == label));
                if gone {
                    w.places.choose(Place { account: Some(account), ..START });
                }
            });
            with_window(|w| w.places.fit());
            reader::all().iter().for_each(|reader| reader.relabel());
            picker::arrived();
            prefs::renew();
        }
        Some(Answer::New(mails)) => {
            with_window(|w| w.list.came(&mails));
            notify::came(mails);
        }
        Some(Answer::Sent(marker)) => {
            composer::sent(&marker);
            recall();
        }
        Some(Answer::Late(marker)) => {
            composer::sent(&marker);
            recall();
            toast::warn("Too late to take back. The message has been sent.");
        }
        Some(Answer::Unsent(marker, why)) => {
            recall();
            if !composer::unsent(&marker, &why) {
                not_sent(&marker, &why);
            }
        }
        // A window with this draft in it says so. Otherwise the button at the foot of the sidebar does.
        Some(Answer::Unkept(marker, why)) => {
            recall();
            composer::unkept(&marker, &why);
        }
        Some(Answer::SignIn(address)) => {
            if !is_lost(&address) {
                let mut there = false;
                with_window(|w| there = w.window.isVisible());
                if !there {
                    notify::lost(&address);
                }
                LOST.with_borrow_mut(|lost| lost.push(address));
                prefs::renew();
            }
            ask_to_sign_in();
        }
        Some(Answer::Face(address, at)) => faces::own(&address, at),
        Some(Answer::SignedIn(address)) => signed_in(&address),
        Some(Answer::NotJoined(address, why)) => {
            measure::log(&format!("not joined: {why:?}"));
            ASKED.set(false);
            if welcome::is_open() {
                welcome::refused(&address, &why);
            } else {
                let (title, text) = why.words(&address);
                say(&title, &text, match why {
                    Why::Company => Some(("Copy Request", || {
                        welcome::copy_request();
                        toast::show("Request copied. Paste it into a message to your administrator.", None, 5.0);
                    })),
                    Why::Closed(_) => Some(("Open Outlook Settings", welcome::open_outlook)),
                    _ => None,
                });
            }
        }
        Some(Answer::NotSignedIn(why)) => {
            measure::log(&format!("not signed in: {why}"));
            ASKED.set(false);
            if welcome::is_open() {
                welcome::ended(&why);
            } else if !why.is_empty() {
                say("Could not sign in", &why, None);
            }
        }
        // The first sentence says what is so, and the rest what that means.
        Some(Answer::Trouble(trouble)) => match trouble.split_once(". ") {
            Some((title, text)) => say(title, text, None),
            None => say(trouble.trim_end_matches('.'), "", None),
        },
        None => return false,
    }
    true
}

/// There is so much unread mail in all Inboxes now.
fn badge(unread: u32) {
    tray::count(unread);
    UNREAD.set(unread);
    number();
    notify::check_again();
}

/// The unread mail of all Inboxes on the icon in the Dock. From Edison's `badge-store.es6`. macOS shows its own number only to who may notify, and
/// only one that was put there after that. Until then we draw it, so that it is there from the first day.
fn number() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let text = match UNREAD.get() {
        0 => None,
        _ if settings::with(|settings| settings.count_badge == "hide") => None,
        unread @ 1..100 => Some(unread.to_string()),
        _ => Some("99+".into()),
    };
    let (theirs, ours) = match notify::may() {
        None | Some(notify::May::All) => (text, None),
        Some(notify::May::NoNumber) => (None, None),
        Some(notify::May::Unasked | notify::May::Nothing) => (None, text),
    };
    tile::draw(mtm, ours);
    NSApplication::sharedApplication(mtm).dockTile().setBadgeLabel(theirs.as_deref().map(NSString::from_str).as_deref());
}

/// Takes the number of macOS away for a moment, because the Dock shows only one that is new.
fn number_again() {
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).dockTile().setBadgeLabel(None);
    }
    later(200, number);
}

/// What the person said about notifications, or macOS for them.
fn may_notify(yes: bool) {
    // Whoever said no a moment ago needs no word about it. The page for notifications in the settings says how to change it.
    if settings::with(|settings| settings.knows_silence) == yes {
        settings::change(|settings| settings.knows_silence = !yes);
    }
}

thread_local! {
    static MAILS: OnceCell<Mails> = const { OnceCell::new() };
    /// The unread mail of all Inboxes, as last counted.
    static UNREAD: Cell<u32> = const { Cell::new(0) };
    static WINDOW: OnceCell<Window> = const { OnceCell::new() };
    /// The engine has saved everything that it was told before the end.
    static SAVED: Cell<bool> = const { Cell::new(false) };
    static UNTOLD: RefCell<Vec<Word>> = const { RefCell::new(vec![]) };
}

pub fn with_mails(f: impl FnOnce(&Mails)) {
    MAILS.with(|m| {
        if let Some(m) = m.get() {
            f(m);
        }
    });
}

pub fn with_window(f: impl FnOnce(&Window)) {
    WINDOW.with(|w| {
        if let Some(w) = w.get() {
            f(w);
        }
    });
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailRoot"]
    pub struct Root;

    impl Root {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// Whoever goes through a window with Tab reaches everything in it, also what came later.
        #[unsafe(method(viewDidMoveToWindow))]
        fn came(&self) {
            if let Some(window) = self.window() && NSApplication::sharedApplication(self.mtm()).isFullKeyboardAccessEnabled() {
                window.setAutorecalculatesKeyViewLoop(true);
            }
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn look_changed(&self) {
            // Comes for each window while macOS is still at it.
            DispatchQueue::main().exec_async(dress);
        }

        /// In a text field the letters are meant, and everywhere else what was done with the mail.
        #[unsafe(method(undo:))]
        fn undo(&self, _sender: Option<&NSObject>) {
            let Some(window) = self.window() else { return };
            if window.firstResponder().is_some_and(|there| there.downcast::<NSText>().is_ok()) {
                if let Some(undo) = window.undoManager().filter(|undo| undo.canUndo()) {
                    undo.undo();
                }
            } else {
                keys::run(keys::What::Undo);
            }
        }
    }
);

define_class!(
    // SAFETY: NSObject has no conditions for subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailDelegate"]
    struct Delegate;

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the methods have the signatures that AppKit calls.
    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationWillFinishLaunching:))]
        fn launching(&self, _note: &NSNotification) {
            measure::mark("app starts");
        }

        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launched(&self, _note: &NSNotification) {
            let mtm = self.mtm();
            measure::mark("app ready");
            if settings::with(|settings| settings.opens_at_login) && !quiet::on() {
                // Nobody asked for a window at that moment. The mail is kept in step without one until somebody does.
                if login::started() {
                    quiet::start_over(true);
                }
                if has_accounts() {
                    show(mtm);
                }
            }
            if !quiet::on() {
                NSApplication::sharedApplication(mtm).activate();
            }
            // Now that the app is active, the window can take the keyboard.
            with_window(|w| w.window.makeKeyAndOrderFront(None));
            // Answers that came before the window was there.
            take_answers();
            net::watch(|online, dear| with_mails(|mails| {
                mails.tell(Event::Online(online));
                mails.tell(Event::Dear(dear));
            }));
            notify::listen(self);
            // The first picture of the window does not wait for it.
            later(1_000, notify::check);
            notify::stay_awake();
            deed::tell_rules();
            with_mails(Mails::go_online);
            // An account may be known from before although its mail is gone, and that takes a moment to find out.
            if !has_accounts() && !quiet::on() {
                later(250, || if !has_accounts() { welcome::open() });
            }
            files::tidy();
            // Without a window nobody looks, and Gmail is asked less often.
            front();
            update::watch();
            with_window(|_| update::opening());
            measure::log("ready");
            measure::start(mtm);
        }

        #[unsafe(method(applicationDidBecomeActive:))]
        fn to_front(&self, _note: &NSNotification) {
            front();
            update::opened();
        }

        #[unsafe(method(applicationDidResignActive:))]
        fn to_back(&self, _note: &NSNotification) {
            front();
        }

        /// What is being written is kept before the program ends, and what was just sent goes out.
        #[unsafe(method(applicationShouldTerminate:))]
        fn may_end(&self, app: &NSApplication) -> NSApplicationTerminateReply {
            if !composer::busy() {
                return NSApplicationTerminateReply::TerminateNow;
            }
            composer::finish();
            let app = MainThreadBound::new(app.retain(), self.mtm());
            // The engine takes one thing after the other, so once it gets here it has saved all of it.
            with_mails(|mails| mails.tell(Event::Reached(Box::new(|| DispatchQueue::main().exec_async(|| SAVED.set(true))))));
            end_soon(app, 0);
            NSApplicationTerminateReply::TerminateLater
        }

        /// A new version takes its place now, because nothing runs that it could disturb.
        #[unsafe(method(applicationWillTerminate:))]
        fn ends(&self, _note: &NSNotification) {
            // Windows close while the program goes away, and whatever hears of that would ask for things that are gone.
            // SAFETY: the delegate watches from its first moment on.
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(self) };
            drafts::leave();
            update::install();
            if RESTARTS.get() && !quiet::open_again() {
                quiet::start_over(false);
            }
        }

        /// Without an account there is no mail to wait for.
        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn ends_with_window(&self, _app: &NSApplication) -> bool {
            // A question about a damaged folder comes before the mail is open, and the program goes on after it.
            MAILS.with(|mails| mails.get().is_some()) && !has_accounts()
        }

        /// A mail link was clicked on a web page, or the way back from Google's page.
        #[unsafe(method(application:openURLs:))]
        fn open_links(&self, _app: &NSApplication, links: &NSArray<NSURL>) {
            for link in links.to_vec().iter().filter_map(|link| link.absoluteString()) {
                let link = link.to_string();
                DispatchQueue::main().exec_async(move || {
                    if link.get(..7).is_some_and(|start| start.eq_ignore_ascii_case("mailto:")) && has_accounts() {
                        composer::write_to(&link);
                    } else {
                        bring();
                    }
                });
            }
        }

        /// Closing the window leaves the program running, as in Edison, so that new mail is still told. The Dock icon brings the window back.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _app: &NSApplication, visible: bool) -> bool {
            if !visible {
                bring();
            }
            true
        }
    }

    impl Delegate {
        /// A window is covered, hidden, closed or put into the Dock, or seen again. Also when the display goes off or the Mac wakes up. Some of
        /// these come before the change and not after it.
        #[unsafe(method(covered:))]
        fn covered(&self, note: &NSNotification) {
            measure::log(&format!("{} {}", note.name(), in_sight()));
            // SAFETY: the name lives as long as the program.
            if &*note.name() == unsafe { NSWindowWillCloseNotification } && let Some(window) = note.object().and_then(|window| window.downcast::<NSWindow>().ok()) {
                reader::closed(&window);
                prefs::closed(&window);
                welcome::closed(&window);
            }
            DispatchQueue::main().exec_async(front);
        }

        /// Another window, or another app, has the keyboard now.
        #[unsafe(method(keyed:))]
        fn keyed(&self, _note: &NSNotification) {
            with_window(|w| {
                let there = w.window.firstResponder().is_some_and(|there| std::ptr::eq(Retained::as_ptr(&there).cast::<List>(), &*w.list));
                w.list.has_keys(there && w.window.isKeyWindow());
            });
            reader::all().iter().for_each(|reader| reader.back());
        }

        /// Another app is in front.
        #[unsafe(method(another:))]
        fn another(&self, _note: &NSNotification) {
            notify::follow();
        }

        /// The Mac wakes up. What was due while it slept is due now.
        #[unsafe(method(woke:))]
        fn woke(&self, _note: &NSNotification) {
            measure::log("the Mac woke up");
            notify::check_again();
            with_mails(|mails| mails.tell(Event::Woke));
        }

        /// The person has chosen another accent colour for their Mac.
        #[unsafe(method(recoloured:))]
        fn recoloured(&self, _note: &NSNotification) {
            DispatchQueue::main().exec_async(dress);
        }

        #[unsafe(method(addAccount:))]
        fn add_account(&self, _sender: Option<&NSObject>) {
            bring();
            add_account();
        }

        #[unsafe(method(deed:))]
        fn deed(&self, item: &NSMenuItem) {
            if let Some(deed) = deed::ALL.get(item.tag() as usize) {
                deed::run(*deed, &deed::targets(item));
            }
        }

        #[unsafe(method(openUnsent:))]
        fn open_unsent(&self, item: &NSMenuItem) {
            with_window(|w| w.foot.pick(item.tag() as usize));
        }

        #[unsafe(method(searchFor:))]
        fn search_for(&self, item: &NSMenuItem) {
            if let Some(words) = item.representedObject().and_then(|words| words.downcast::<NSString>().ok()) {
                bring();
                with_window(|w| w.header.search(&words.to_string()));
            }
        }

        #[unsafe(method(muteSender:))]
        fn mute_sender(&self, item: &NSMenuItem) {
            item.representedObject().and_then(|address| address.downcast::<NSString>().ok()).inspect(|address| deed::mute(&address.to_string()));
        }

        /// One of the commands that also have keys.
        #[unsafe(method(command:))]
        fn command(&self, item: &NSMenuItem) {
            if let Some(key) = keys::KEYS.get(item.tag() as usize) {
                bring();
                if has_accounts() {
                    keys::run(key.what);
                }
            }
        }

        #[unsafe(method(goToAccount:))]
        fn go_to_account(&self, item: &NSMenuItem) {
            bring();
            let mut account = None;
            with_mails(|mails| account = (item.tag() as usize).checked_sub(1).and_then(|n| mails.accounts.borrow().get(n).map(|own| own.id)));
            with_window(|w| w.places.choose(Place { account, ..START }));
        }

        #[unsafe(method(messageViewer:))]
        fn message_viewer(&self, _sender: Option<&NSObject>) {
            bring();
        }

        #[unsafe(method(showSettings:))]
        fn show_settings(&self, _sender: Option<&NSObject>) {
            prefs::open(prefs::last(), None);
        }

        /// Asks for a new version, or starts the one that is ready. The settings show how that goes.
        #[unsafe(method(newVersion:))]
        fn new_version(&self, _sender: Option<&NSObject>) {
            if let update::State::Ready(_) = update::state() {
                return update::restart();
            }
            prefs::open(prefs::Tab::General, None);
            update::check();
        }

        #[unsafe(method(importMail:))]
        fn import_mail(&self, _sender: Option<&NSObject>) {
            bring();
            import::open();
        }

        #[unsafe(method(stopImport:))]
        fn stop_import(&self, _sender: Option<&NSObject>) {
            with_mails(|mails| mails.tell(Event::StopBringing));
        }

        #[unsafe(method(showKeys:))]
        fn show_keys(&self, _sender: Option<&NSObject>) {
            prefs::open(prefs::Tab::Shortcuts, None);
        }

        #[unsafe(method(readAll:))]
        fn read_all(&self, _sender: Option<&NSObject>) {
            with_window(|w| if w.window.isVisible() { read_all(w.place()) });
        }

        #[unsafe(method(showTemplates:))]
        fn show_templates(&self, _sender: Option<&NSObject>) {
            prefs::open(prefs::Tab::Templates, None);
        }

        #[unsafe(method(placeMail:))]
        fn place_mail(&self, item: &NSMenuItem) {
            let Some((_, name, _)) = panes::ALL.get(item.tag() as usize) else { return };
            prefs::choose(|settings| settings.reading_pane = (*name).into());
        }

        #[unsafe(method(joinMails:))]
        fn join_mails(&self, _sender: Option<&NSObject>) {
            prefs::choose(|settings| settings.conversations = !settings.conversations);
        }

        #[unsafe(method(openPage:))]
        fn open_page(&self, item: &NSMenuItem) {
            let Some((_, page)) = PAGES.get(item.tag() as usize) else { return };
            let url = if page.contains(':') {
                objc2_foundation::NSURL::URLWithString(&NSString::from_str(page))
            } else {
                std::env::current_exe().ok().and_then(|own| Some(own.parent()?.parent()?.join("Resources").join(page))).map(|file| objc2_foundation::NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy())))
            };
            if let Some(url) = url {
                objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        /// The words of an entry follow the conversations that it would work on.
        #[unsafe(method(validateMenuItem:))]
        fn validate(&self, item: &NSMenuItem) -> bool {
            match item.action() {
                Some(action) if action == sel!(deed:) => deed::validate(item),
                Some(action) if action == sel!(stopImport:) => DOING.get().bringing > 0,
                Some(action) if action == sel!(placeMail:) => {
                    item.setState(isize::from(panes::ALL.get(item.tag() as usize).is_some_and(|one| one.0 == panes::kind())));
                    true
                }
                Some(action) if action == sel!(joinMails:) => {
                    item.setState(isize::from(!settings::is_apart()));
                    true
                }
                _ => true,
            }
        }

        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn shows(&self, _center: &NSObject, _notification: &NSObject, how: &Block<dyn Fn(usize)>) {
            const SOUND_LIST_BANNER: usize = 1 << 1 | 1 << 3 | 1 << 4;
            how.call((SOUND_LIST_BANNER,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(&self, _center: &NSObject, response: &NSObject, done: &Block<dyn Fn()>) {
            let mail = notify::clicked(response);
            match (notify::chosen(response), mail) {
                (notify::Chosen::Act(action), Some(mail)) => {
                    with_mails(|mails| mails.act(&[mail], action));
                    return done.call(());
                }
                (notify::Chosen::Copy, Some(mail)) => {
                    with_mails(|mails| mails.code(mail).iter().for_each(|code| paper::copy_code(code)));
                    return done.call(());
                }
                _ => {}
            }
            DispatchQueue::main().exec_async(move || {
                bring();
                with_window(|w| w.come_up(mail));
            });
            done.call(());
        }
    }
);

/// Ends the program as soon as everything is saved and sent, or after ten seconds. What did not go out by then leaves after the next start.
fn end_soon(app: MainThreadBound<Retained<NSApplication>>, turn: u32) {
    if turn == 80 {
        composer::rescue();
    }
    if turn >= 100 || SAVED.get() && !composer::leaving() {
        let mtm = MainThreadMarker::new().expect("the main queue runs on the main thread");
        return app.get(mtm).replyToApplicationShouldTerminate(true);
    }
    let _ = DispatchQueue::main().after(DispatchTime::try_from(Duration::from_millis(100)).unwrap_or(DispatchTime::NOW), move || end_soon(app, turn + 1));
}

/// The window is asked and not the app: the app counts as seen for as long as its menu bar is.
pub fn in_sight() -> bool {
    let mut seen = false;
    with_window(|w| seen = w.window.isVisible() && w.window.occlusionState().contains(NSWindowOcclusionState::Visible));
    seen
}

/// Puts the button for a new version into the window, if there is one.
pub fn offer(version: &str) {
    with_window(|w| w.foot.offer(&format!("Mailwoot {version} is ready")));
}

/// Whether the person has Mailwoot in front of them.
pub fn is_looked_at() -> bool {
    MainThreadMarker::new().is_some_and(|mtm| NSApplication::sharedApplication(mtm).isActive()) && in_sight()
}

/// Whether the program could start itself again now and look as it did: the window with the mail is the only one, the person looks at it, and
/// nothing is being written, searched, picked, fetched or pressed.
pub fn is_at_rest() -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let app = NSApplication::sharedApplication(mtm);
    let mut signing_in = false;
    with_mails(|mails| signing_in = mails.signing_in.get().is_some_and(|since| since.elapsed() < quiet::SIGNING_IN));
    let mut goes_on = vec![
        ("not looked at", !is_looked_at()),
        ("a button of the mouse is down", NSEvent::pressedMouseButtons() != 0),
        ("a mail is being written", composer::busy()),
        ("the model comes", drafts::is_coming()),
        ("mail is imported", DOING.get().bringing > 0),
        ("signing in", signing_in),
        // A menu or a drag has the main loop for itself.
        ("the main loop is taken", NSRunLoop::mainRunLoop().currentMode().is_some_and(|mode| &*mode != ns_string!("kCFRunLoopDefaultMode"))),
    ];
    with_window(|w| {
        let toast = toast::window();
        let is_other = |window: &NSWindow| window.isVisible() && *window != *w.window && toast.as_ref().is_none_or(|toast| *window != ***toast);
        goes_on.extend([
            ("something hangs on the window", w.window.attachedSheet().is_some()),
            ("another window", app.windows().to_vec().iter().any(|window| window.styleMask().contains(NSWindowStyleMask::Titled) && is_other(window))),
            ("a panel", w.window.childWindows().is_some_and(|all| all.to_vec().iter().any(|window| is_other(window)))),
            ("full screen", w.window.styleMask().contains(NSWindowStyleMask::FullScreen)),
            ("a search", !w.header.typed().trim().is_empty()),
            ("several mails are picked", w.list.meant().len() > 1),
        ]);
    });
    let what = goes_on.iter().find(|(_, is)| *is);
    if let Some((what, _)) = what {
        measure::log(&format!("update: not by itself now, {what}"));
    }
    what.is_none()
}

/// New mail is asked for more often while the person looks at the window.
fn front() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let seen = in_sight();
    with_mails(|mails| mails.tell(Event::Front(NSApplication::sharedApplication(mtm).isActive() && seen)));
    look(seen);
    quiet::look();
    notify::offer();
}

/// Comes to the front when the browser is done. macOS does not let a program take the place of another one by itself, and `open` may do it.
/// It takes a moment, so not on the main thread.
pub fn forward() {
    if let Some(app) = std::env::current_exe().ok().as_deref().and_then(|path| path.ancestors().nth(3)).filter(|app| app.extension().is_some_and(|end| end == "app")) {
        let _ = std::process::Command::new("/usr/bin/open").arg(app).status();
    }
}

/// The window, in front of everything else. Makes it if the program ran without one.
fn bring() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    NSApplication::sharedApplication(mtm).activate();
    if !has_accounts() {
        return welcome::open();
    }
    let (mut there, mut seen) = (false, false);
    with_window(|w| (there, seen) = (true, w.window.isVisible() || w.window.isMiniaturized()));
    if !there {
        show(mtm);
    }
    with_window(|w| w.window.makeKeyAndOrderFront(None));
    if !seen {
        update::opening();
    }
    ask_to_sign_in();
    measure::log(if there { "window back" } else { "window made" });
}

/// So long the window has to be out of sight before it lets go of what it has drawn.
const UNSEEN: u64 = 20;

thread_local! {
    /// Counts how often the window came into sight or went out of it, and whether it is at rest.
    static SIGHT: Cell<(u32, bool)> = const { Cell::new((0, false)) };
}

/// Drawing the window again takes a few milliseconds, and keeping its pictures takes many times the memory of the mail itself. So a window that
/// nobody sees keeps none.
fn look(seen: bool) {
    let (turn, rests) = SIGHT.get();
    SIGHT.set((turn + 1, rests && !seen));
    if seen && rests {
        with_window(|w| {
            w.grounds().iter().for_each(|pane| each(pane, &|view| view.setNeedsDisplay(true)));
            w.reader.wake();
        });
    } else if !seen && !rests {
        // Trials do not wait that long.
        let unseen = option("--unseen").and_then(|seconds| seconds.parse().ok()).unwrap_or(UNSEEN);
        let soon = DispatchTime::try_from(Duration::from_secs(unseen)).unwrap_or(DispatchTime::NOW);
        // Asked again then: a window that is seen after all must never stay empty.
        let _ = DispatchQueue::main().after(soon, move || if SIGHT.get() == (turn + 1, false) && !in_sight() {
            SIGHT.set((turn + 1, true));
            measure::log("rests");
            let gone = RefCell::new(vec![]);
            with_window(|w| {
                w.reader.rest();
                // SAFETY: a layer may lose its picture at any time.
                w.grounds().iter().for_each(|pane| each(pane, &|view| {
                    gone.borrow_mut().extend(tiles::pictures(view));
                    tiles::drop_all(view);
                    view.layer().inspect(|layer| unsafe { layer.setContents(None) });
                }));
            });
            // Without this macOS holds on to the pictures until the window is seen again.
            // SAFETY: the method takes nothing and gives nothing back.
            let () = unsafe { msg_send![class!(CATransaction), flush] };
            tiles::empty(&gone.into_inner());
            engine::give_back();
        });
    }
}

/// Whether everything that was drawn is given back, because nobody sees the window.
fn rests() -> bool {
    SIGHT.get().1
}

fn each(view: &NSView, f: &dyn Fn(&NSView)) {
    f(view);
    view.subviews().to_vec().iter().for_each(|view| each(view, f));
}

/// Takes on the light or the dark look, as the person or their Mac wants it.
pub fn dress() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let (theme, adapts) = settings::with(|settings| (settings.theme.clone(), settings.adaptive_color));
    // SAFETY: the names live as long as the program.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let wanted = match &*theme {
        "light" => Some(light),
        "dark" => Some(dark),
        _ => None,
    };
    let now = app.appearance().map(|look| look.name());
    if now.as_deref() != wanted {
        app.setAppearance(wanted.and_then(NSAppearance::appearanceNamed).as_deref());
    }
    let best = app.effectiveAppearance().bestMatchFromAppearancesWithNames(&NSArray::from_slice(&[light, dark]));
    if draw::dress(best.as_deref() == Some(dark), adapts, settings::is_paper()) {
        redraw();
    }
}

/// A setting was changed: everything that hangs on one looks at it again.
pub fn settle() {
    dress();
    number();
    with_mails(Mails::dress);
    menu();
    with_window(|w| {
        let moved = w.arrange();
        w.places.fit();
        // The heights of the rows may be others now.
        let (place, typed) = (w.place(), w.header.typed());
        with_mails(|mails| {
            if typed.trim().is_empty() {
                w.header.name(&mails.title(place));
            }
            if APART.replace(settings::is_apart()) == settings::is_apart() {
                return mails.list_again(place, typed.trim());
            }
            // The rows are others now, and what is open stays open.
            if let Some((_, all)) = w.reader.opened().and_then(|mail| mails.conversation(mail)) {
                *w.back.borrow_mut() = all;
            }
            mails.list(place, typed.trim());
        });
        // The list has another height beside, over or under the mail.
        if moved && let Some(n) = w.list.chosen() {
            w.list.redraw();
            w.list.reveal(n);
        }
    });
    redraw();
}

/// The same when nothing more was changed for a moment.
pub fn settle_soon() {
    thread_local! {
        static TURN: Cell<u32> = const { Cell::new(0) };
    }
    let turn = TURN.get() + 1;
    TURN.set(turn);
    let _ = DispatchQueue::main().after(DispatchTime::try_from(Duration::from_millis(400)).unwrap_or(DispatchTime::NOW), move || if TURN.get() == turn { settle() });
}

/// Draws everything again, because the look or a setting changed.
pub fn redraw() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let (ground, table) = draw::themed(|t| (t.ground(), t.table()));
    for window in NSApplication::sharedApplication(mtm).windows().to_vec() {
        let Some(root) = window.contentView() else { continue };
        let mut mail = root.downcast_ref::<Root>().is_some();
        let mut main = false;
        with_window(|w| main = w.window == window);
        mail |= main;
        if mail || composer::is_ground(&root) || prefs::is_it(&window) {
            window.setBackgroundColor(Some(if main { &table } else { &ground }));
        }
        each(&root, &|view| {
            tiles::drop_all(view);
            view.setNeedsDisplay(true);
        });
    }
    with_window(|w| {
        w.list.redraw();
        w.places.fit();
    });
    with_window(|w| {
        w.header.redress();
        w.panes.dress();
    });
    composer::arrange();
    reader::all().iter().for_each(|reader| reader.redress());
}

/// Puts the window on the screen. macOS takes a tenth of a second to get an app going, so this happens before that and not after it.
fn show(mtm: MainThreadMarker) {
    WINDOW.with(|w| w.set(build(mtm)).ok());
    measure::mark("window made");
    with_window(|w| w.header.name("All Inboxes"));
    // The first picture has mail in it: what was there last time, or on the very first start the real list. A program that ran without a window
    // for hours asks for the list of now.
    let mut kept = None;
    // The same goes for the first account, whose mail is still on its way.
    let new = DOING.get().listing;
    with_mails(|mails| if quiet::on() || new { mails.list(START, "") } else { kept = mails.first() });
    if let Some((found, counts)) = kept {
        with_window(|w| {
            w.list.show(found);
            w.known.set(true);
            w.places.count(counts);
            w.tell();
        });
    } else {
        let (since, mut empty) = (std::time::Instant::now(), true);
        while empty && let Some(left) = Duration::from_millis(if new { 100 } else { 1500 }).checked_sub(since.elapsed()) && take_answer(left) {
            // The first list counts also when it is empty, or whoever has an empty Inbox would wait for nothing.
            with_window(|w| empty = !w.known.get());
        }
        with_mails(Mails::counts);
    }
    with_window(|w| {
        w.window.makeKeyAndOrderFront(None);
        w.window.makeFirstResponder(Some(&w.list));
        measure::mark("list filled");
        w.window.displayIfNeeded();
        measure::mark("drawn");
        // SAFETY: the method takes nothing and gives nothing back.
        let () = unsafe { msg_send![class!(CATransaction), flush] };
        measure::mark("picture sent");
        measure::proof(&w.window);
    });
    DispatchQueue::main().exec_async(|| {
        measure::mark("reader starts");
        // Whoever was quick has chosen a mail already.
        with_window(|w| if w.list.meant().is_empty() { w.reader.close(w.list.mail(0)) });
        with_mails(|mails| mails.know());
        measure::mark("reader made");
        with_window(Window::settle);
        if let Some(spot) = option("--at") {
            with_window(|w| w.come_back(&spot));
        }
        UNTOLD.take().into_iter().for_each(|word| say(&word.title, &word.text, word.help));
        ask_to_sign_in();
    });
}

/// An empty ground for a window, with its first point at the top left.
pub fn root(mtm: MainThreadMarker, wide: f64, high: f64) -> Retained<Root> {
    // SAFETY: the usual way to make a view.
    let root: Retained<Root> = unsafe { msg_send![Root::alloc(mtm), initWithFrame: rect(0.0, 0.0, wide, high)] };
    root.setWantsLayer(true);
    root
}

/// The window that the person works in, or the one with the mail.
pub fn with_front_window(f: impl FnOnce(&NSWindow)) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    match NSApplication::sharedApplication(mtm).keyWindow().filter(|window| window.sheetParent().is_none()) {
        Some(window) => f(&window),
        None => with_window(|w| f(&w.window)),
    }
}

/// Shows in the window with the mail what fits this search, from every account.
pub fn seek(text: &str) {
    with_window(|w| {
        w.window.makeKeyAndOrderFront(None);
        w.places.choose(START);
        w.header.search(text);
    });
}

/// Asks with these buttons, the first one being the usual one, and one to cancel. `then` gets the number of the button.
pub fn ask(title: &str, text: &str, buttons: &[String], then: impl Fn(usize) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let alert = NSAlert::new(mtm);
    // While a question hangs on a window, macOS does not end the program and does not say so. To quit is an answer too.
    alert.window().setPreventsApplicationTerminationWhenModal(false);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(text));
    buttons.iter().for_each(|name| _ = alert.addButtonWithTitle(&NSString::from_str(name)));
    alert.addButtonWithTitle(&NSString::from_str(if buttons.is_empty() { "OK" } else { "Cancel" }));
    let count = buttons.len();
    let chosen = RcBlock::new(move |button: NSModalResponse| {
        let n = (button - NSAlertFirstButtonReturn) as usize;
        if n < count {
            then(n);
        }
    });
    with_front_window(|window| alert.beginSheetModalForWindow_completionHandler(window, Some(&chosen)));
}

/// Asks for a line of text.
pub fn prompt(title: &str, value: &str, button: &str, then: impl Fn(String) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.addButtonWithTitle(&NSString::from_str(button));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), rect(0.0, 0.0, 260.0, 24.0));
    field.setStringValue(&NSString::from_str(value));
    alert.setAccessoryView(Some(&field));
    alert.window().setInitialFirstResponder(Some(&field));
    let chosen = RcBlock::new(move |button: NSModalResponse| {
        let typed = field.stringValue().to_string().trim().to_string();
        if button == NSAlertFirstButtonReturn && !typed.is_empty() {
            then(typed);
        }
    });
    with_front_window(|window| alert.beginSheetModalForWindow_completionHandler(window, Some(&chosen)));
}

/// The ground that a view of ours stands on, inside whatever AppKit has put around it.
pub fn ground(view: &NSView) -> Option<Retained<NSView>> {
    // SAFETY: the views above it stay for as long as this one is in them.
    let mut at = unsafe { view.superview() };
    while let Some(up) = at.take_if(|up| up.downcast_ref::<Root>().is_none()) {
        // SAFETY: as above.
        at = unsafe { up.superview() };
    }
    at
}

/// One of the panes side by side, with a ground that ends under the toolbar.
pub fn pane(mtm: MainThreadMarker, wide: f64, high: f64) -> (Retained<NSViewController>, Retained<Root>) {
    let (whole, ground) = (NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, wide, high)), root(mtm, wide, high));
    ground.setTranslatesAutoresizingMaskIntoConstraints(false);
    whole.addSubview(&ground);
    let free = whole.safeAreaLayoutGuide();
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        ground.topAnchor().constraintEqualToAnchor(&free.topAnchor()),
        ground.bottomAnchor().constraintEqualToAnchor(&whole.bottomAnchor()),
        ground.leadingAnchor().constraintEqualToAnchor(&whole.leadingAnchor()),
        ground.trailingAnchor().constraintEqualToAnchor(&whole.trailingAnchor()),
    ]));
    let keeper = NSViewController::new(mtm);
    keeper.setView(&whole);
    (keeper, ground)
}

fn build(mtm: MainThreadMarker) -> Window {
    let area = NSScreen::mainScreen(mtm).map_or(rect(0.0, 0.0, 1440.0, 900.0), |s| s.visibleFrame());
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView;
    // SAFETY: the usual way to make a window. It is kept for as long as the program runs, so AppKit may not release it.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), area, style, NSBackingStoreType::Buffered, false);
        window.setReleasedWhenClosed(false);
        window
    };
    measure::mark("empty window");
    window.setBackgroundColor(Some(&draw::themed(|t| t.table())));

    let (high, rest) = (area.size.height, (area.size.width - sidebar::WIDTH - list::WIDTH).max(300.0));
    let ((side, at_side), (middle, at_list), (right, at_mail)) = (pane(mtm, sidebar::WIDTH, high), pane(mtm, list::WIDTH, high), pane(mtm, rest, high));
    let all = Fit::ViewWidthSizable | Fit::ViewHeightSizable;
    let add = |ground: &Root, view: &NSView| {
        view.setAutoresizingMask(all);
        ground.addSubview(view);
    };
    let (scroll, places) = Places::new(mtm, rect(0.0, 0.0, sidebar::WIDTH, high));
    add(&at_side, &scroll);
    measure::mark("sidebar");
    let (scroll, list) = List::new(mtm, rect(0.0, 0.0, list::WIDTH, high));
    add(&at_list, &scroll);
    measure::mark("list");
    let mut data = PathBuf::new();
    with_mails(|mails| data = mails.dir().into());
    let reader = Rc::new(Reader::new(mtm, rect(0.0, 0.0, rest, high), data));
    add(&at_mail, &reader.scroll);

    measure::mark("our views");
    // A trial starts the same each time, or its figures say nothing.
    let trial = measure::on() || option("--tour").is_some();
    let panes = panes::Panes::new(mtm, &side, (middle, at_list), (right, at_mail), trial);
    // The window takes the size of what it holds. When that is the right one from the start, everything in it finds its place once and not twice.
    panes.whole().view().setFrame(rect(0.0, 0.0, area.size.width, area.size.height));
    window.setContentViewController(Some(panes.whole()));
    measure::mark("panes");
    let header = Header::new(&window, Some(panes.split()));
    measure::mark("toolbar");
    window.setFrame_display(area, false);
    measure::mark("frame");
    if panes.kind() == panes::Kind::Off {
        panes.hang(&[&reader.scroll]);
        reader.scroll.setHidden(true);
    }
    panes.measure();
    panes.dress();
    [places.enclosingScrollView(), list.enclosingScrollView()].into_iter().flatten().for_each(|scroll| panes::enlarge(&scroll));
    if !trial {
        window.setFrameAutosaveName(ns_string!("mail"));
    }
    panes::hold(&window);
    let foot = foot::Foot::new(places.enclosingScrollView().expect("the places scroll"));
    Window { window, header, places, list, reader, panes, place: Cell::new(START), wanted: RefCell::default(), back: RefCell::default(), before: Cell::new(None), searches: Cell::new(0), acting: Cell::new(false), asking: Cell::new(false), foot, known: Cell::new(false) }
}

/// Pages of this project, and one file inside the app.
const PAGES: [(&str, &str); 5] = [
    ("Mailwoot Help", "https://github.com/blackshrub/mailwoot#readme"),
    ("Report a Problem\u{2026}", concat!("https://github.com/blackshrub/mailwoot/issues/new?body=Mailwoot%20", env!("CARGO_PKG_VERSION"), "%0A%0AWhat%20happened%3A%0A%0AWhat%20I%20expected%3A%0A")),
    ("View License", "https://github.com/blackshrub/mailwoot/blob/main/LICENSE"),
    ("Licenses of Its Libraries", "Licences.txt"),
    ("Privacy Policy", "https://mailwoot.com/privacy/"),
];

/// The menu bar after a change of the accounts or the keys. macOS puts entries of its own into it, and would do so once more in a new one.
fn renew_menu(bar: &NSMenu, accounts: impl Fn() -> Vec<Retained<NSMenuItem>>) {
    for menu in bar.itemArray().to_vec().iter().filter_map(|holder| holder.submenu()) {
        let mut at = None;
        for (n, item) in menu.itemArray().to_vec().iter().enumerate() {
            let (action, tag) = (item.action(), item.tag() as usize);
            if action == Some(sel!(deed:)) {
                deed::ALL.get(tag).inspect(|deed| keys::show(item, keys::of(**deed)));
            } else if action == Some(sel!(command:)) {
                keys::KEYS.get(tag).inspect(|key| keys::show(item, key.keys()));
            } else if action == Some(sel!(goToAccount:)) {
                at.get_or_insert(n);
                menu.removeItem(item);
            }
        }
        if let Some(at) = at {
            accounts().iter().enumerate().for_each(|(n, item)| menu.insertItem_atIndex(item, (at + n) as isize));
        }
    }
}

thread_local! {
    /// Whether the menu bar was made by us.
    static MENU: Cell<bool> = const { Cell::new(false) };
}

/// Makes the menu bar, or brings it up to date.
pub fn menu() {
    use deed::Deed;
    use keys::What;
    enum Entry {
        Line,
        /// A method that some object in the window or the app has, with its key.
        Do(&'static str, Sel, &'static str, Held),
        Deed(Deed),
        Key(&'static str, What),
        Page(usize),
        /// A place for the mail.
        Pane(usize),
        /// Whether a row is a conversation.
        Talks,
        Grey(String),
        Services,
        Accounts,
    }
    use Entry::{Accounts, Do, Grey, Key, Line, Page, Pane, Services, Talks};
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let (none, cmd) = (Held::empty(), Held::Command);
    let more = |held: Held| Held::Command | held;
    let make = |title: &str, action: Option<Sel>| {
        // SAFETY: every action exists on the delegate or on objects in the responder chain.
        unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(title), action, &NSString::new()) }
    };
    let accounts = || {
        let mut names = vec!["All Accounts".to_string()];
        with_mails(|mails| names.extend(mails.accounts.borrow().iter().map(|own| own.name.clone())));
        names.iter().enumerate().map(|(n, name)| {
            let item = make(name, Some(sel!(goToAccount:)));
            item.setTag(n as isize);
            if n < 9 {
                item.setKeyEquivalent(&NSString::from_str(&(n + 1).to_string()));
            }
            item
        }).collect::<Vec<_>>()
    };
    // macOS may have put a menu of its own there while ours waited for the window.
    let made = MENU.replace(true);
    if let Some(bar) = app.mainMenu().filter(|_| made) {
        tray::renew();
        return renew_menu(&bar, accounts);
    }
    let bar = NSMenu::new(mtm);
    let menus = [
        ("Mailwoot", vec![
            Do("About Mailwoot", sel!(orderFrontStandardAboutPanel:), "", none), Page(2), Page(3), Grey(format!("Version {}", env!("CARGO_PKG_VERSION"))), Line,
            Do("Check for Updates\u{2026}", sel!(newVersion:), "", none), Line, Do("Settings\u{2026}", sel!(showSettings:), ",", cmd), Do("Add Account\u{2026}", sel!(addAccount:), "", none), Line, Services, Line,
            Do("Hide Mailwoot", sel!(hide:), "h", cmd), Do("Hide Others", sel!(hideOtherApplications:), "h", more(Held::Option)), Do("Show All", sel!(unhideAllApplications:), "", none), Line,
            Do("Quit Mailwoot", sel!(terminate:), "q", cmd),
        ]),
        ("File", vec![Key("New Message", What::New), Key("Check for Mail", What::Refresh), Line, Do("Import Mail\u{2026}", sel!(importMail:), "", none), Do("Stop Importing", sel!(stopImport:), "", none), Line, Do("Close Window", sel!(performClose:), "w", cmd), Entry::Deed(Deed::Print)]),
        ("Edit", vec![
            Do("Undo", sel!(undo:), "z", cmd), Do("Redo", sel!(redo:), "z", more(Held::Shift)), Line, Do("Cut", sel!(cut:), "x", cmd), Do("Copy", sel!(copy:), "c", cmd),
            Do("Paste", sel!(paste:), "v", cmd), Do("Paste without Style", sel!(pasteAsPlainText:), "v", more(Held::Option | Held::Shift)), Do("Select All", sel!(selectAll:), "a", cmd), Line,
            Entry::Deed(Deed::Find), Key("Find Next", What::Hit(1)), Key("Find Previous", What::Hit(-1)), Key("Search All Mail", What::Search), Line,
            Do("Start Dictation\u{2026}", sel!(startDictation:), "", none), Do("Emoji & Symbols", sel!(orderFrontCharacterPalette:), " ", more(Held::Control)),
        ]),
        ("View", vec![
            Key("Newer Conversation", What::Step(-1)), Key("Older Conversation", What::Step(1)), Line, Key("Go to All Inboxes", What::Go(Folder::Inbox)), Key("Go to Unread", What::Go(Folder::Unread)),
            Key("Go to Sent", What::Go(Folder::Sent)), Line, Pane(0), Pane(1), Pane(2), Line, Talks, Line, Do("Show Sidebar", sel!(toggleSidebar:), "s", more(Held::Control)),
        ]),
        ("Message", vec![
            Entry::Deed(Deed::Reply), Entry::Deed(Deed::ReplyAll), Entry::Deed(Deed::Forward), Line, Entry::Deed(Deed::Accept), Entry::Deed(Deed::Maybe), Entry::Deed(Deed::Decline), Line, Entry::Deed(Deed::Archive), Entry::Deed(Deed::Flag), Entry::Deed(Deed::Trash), Entry::Deed(Deed::Move),
            Entry::Deed(Deed::Labels), Entry::Deed(Deed::Snooze), Entry::Deed(Deed::Remind), Entry::Deed(Deed::Pin), Line, Entry::Deed(Deed::Read), Do("Mark All as Read\u{2026}", sel!(readAll:), "", none), Entry::Deed(Deed::Spam), Entry::Deed(Deed::Rule), Entry::Deed(Deed::Block), Entry::Deed(Deed::Leave), Line,
            Entry::Deed(Deed::Popout), Entry::Deed(Deed::CopyLink), Entry::Deed(Deed::Pdf), Entry::Deed(Deed::Original),
        ]),
        ("Window", vec![
            Do("Minimize", sel!(performMiniaturize:), "m", cmd), Do("Zoom", sel!(performZoom:), "m", more(Held::Control | Held::Option)), Line, Do("Message Viewer", sel!(messageViewer:), "0", cmd), Line,
            Accounts, Do("Add Account\u{2026}", sel!(addAccount:), "", none), Line, Do("Bring All to Front", sel!(arrangeInFront:), "", none),
        ]),
        ("Help", vec![Page(0), Do("Keyboard Shortcuts", sel!(showKeys:), "", none), Line, Page(1), Page(4)]),
    ];
    for (name, entries) in menus {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(name));
        for entry in entries {
            let item = match entry {
                Line => NSMenuItem::separatorItem(mtm),
                Do(title, action, key, held) => {
                    let item = make(title, Some(action));
                    item.setKeyEquivalent(&NSString::from_str(key));
                    item.setKeyEquivalentModifierMask(held);
                    item
                }
                Entry::Deed(deed) => {
                    let item = make(deed.name(0, 0), Some(sel!(deed:)));
                    item.setTag(deed.tag());
                    keys::show(&item, keys::of(deed));
                    item
                }
                Key(title, what) => {
                    let item = make(title, Some(sel!(command:)));
                    if let Some(n) = keys::KEYS.iter().position(|key| key.what == what) {
                        item.setTag(n as isize);
                        keys::show(&item, keys::KEYS[n].keys());
                        deed::picture(&item, match what {
                            What::New => "square.and.pencil",
                            What::Refresh => "arrow.clockwise",
                            What::Search => "text.magnifyingglass",
                            What::Step(by) | What::Hit(by) => if by < 0 { "chevron.up" } else { "chevron.down" },
                            What::Go(Folder::Inbox) => "tray.2",
                            What::Go(Folder::Unread) => "envelope.badge",
                            _ => "paperplane",
                        });
                    }
                    item
                }
                Page(n) => {
                    let item = make(PAGES[n].0, Some(sel!(openPage:)));
                    item.setTag(n as isize);
                    item
                }
                Pane(n) => {
                    let item = make(&format!("Reading Pane: {}", panes::ALL[n].2), Some(sel!(placeMail:)));
                    item.setTag(n as isize);
                    item
                }
                Talks => make("Group by Conversation", Some(sel!(joinMails:))),
                Grey(title) => make(&title, None),
                Services => {
                    let (item, services) = (make("Services", None), NSMenu::new(mtm));
                    item.setSubmenu(Some(&services));
                    app.setServicesMenu(Some(&services));
                    item
                }
                Accounts => {
                    accounts().iter().for_each(|item| menu.addItem(item));
                    continue;
                }
            };
            menu.addItem(&item);
        }
        match name {
            "Window" => app.setWindowsMenu(Some(&menu)),
            "Help" => app.setHelpMenu(Some(&menu)),
            _ => {}
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    }
    // macOS would add dictation and emoji by itself, and did so more than once. They are ours, so each is there once. The full screen comes from
    // macOS alone, because it adds its own entry whatever we ask.
    let own = NSUserDefaults::standardUserDefaults();
    own.setBool_forKey(true, ns_string!("NSDisabledDictationMenuItem"));
    own.setBool_forKey(true, ns_string!("NSDisabledCharacterPaletteMenuItem"));
    app.setMainMenu(Some(&bar));
}

/// Who the app is for macOS. The same as in `Info.plist`.
pub const ID: &str = "com.mailwoot.app";
/// Who it was until 23 December 2026. What was kept under this name moves over once.
pub const OLD_ID: &str = "local.email";

/// Where the mail is.
fn home() -> PathBuf {
    let all = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support");
    let (own, old) = (all.join(ID), all.join(OLD_ID));
    if own.exists() || !old.exists() {
        return own;
    }
    // Two programs never work on the same mail. The old one can be stopped at any moment.
    for app in NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(OLD_ID)).to_vec() {
        // SAFETY: a program has a number, and `kill` takes numbers only.
        let gone = unsafe {
            let id: libc::pid_t = msg_send![&app, processIdentifier];
            libc::kill(id, libc::SIGTERM);
            (0..100).any(|_| {
                std::thread::sleep(Duration::from_millis(50));
                libc::kill(id, 0) != 0
            })
        };
        if !gone {
            return old;
        }
    }
    // The mail stays where it is when it cannot be moved.
    if std::fs::rename(&old, &own).is_ok() { own } else { old }
}

/// Has a framework of macOS that only some people need, and says whether it is there. Those that everybody needs come with the program.
pub fn library(name: &str) -> bool {
    let path = std::ffi::CString::new(format!("/System/Library/Frameworks/{name}.framework/{name}")).expect("a name has no zero in it");
    // SAFETY: the frameworks of macOS may be loaded at any time, and they stay.
    unsafe { !libc::dlopen(path.as_ptr(), libc::RTLD_LAZY).is_null() }
}

/// What follows `name` on the command line.
pub fn option(name: &str) -> Option<String> {
    std::env::args().skip_while(|a| a != name).nth(1)
}

/// Parts of macOS that AppKit loads by itself while the window waits: the first when the app starts, the second before the first picture is on the
/// screen. Loaded here at the same time, they are there when AppKit asks. A macOS that has them elsewhere takes no notice.
fn load() {
    engine::haste(engine::Haste::Now);
    for part in [c"/System/Library/PrivateFrameworks/LinkServices.framework/LinkServices", c"/System/Library/PrivateFrameworks/WritingToolsUI.framework/WritingToolsUI"] {
        // SAFETY: the name ends with a zero, and nothing of the part is used here.
        unsafe { libc::dlopen(part.as_ptr(), libc::RTLD_LAZY) };
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some(engine::face::PAINTER) {
        return engine::face::be_painter();
    }
    if std::env::args().nth(1).as_deref() == Some(engine::inside::READER) {
        return engine::inside::be_reader(inside::read);
    }
    // Trial only: time for the profiler to look at this program before it starts.
    if let Some(wait) = option("--hold").and_then(|wait| wait.parse().ok()) {
        std::thread::sleep(Duration::from_millis(wait));
    }
    // Trial only: fills a folder with invented mail and stops.
    if let Some(dir) = option("--sample") {
        let count = option("--count").and_then(|n| n.parse().ok()).unwrap_or(230_000);
        sample::fill(dir.as_ref(), count, engine::when::now()).expect("the folder can be filled");
        // One look at it, so that the trial starts as it would on any other day.
        let mails = Mails::open(dir.into(), START).expect("the new folder can be opened");
        while !matches!(mails.answered(Duration::from_secs(60)), Some(Answer::Counts(_)) | None) {}
        return;
    }
    // Trial only: whether macOS lets this signature use an entry in the Keychain.
    if let Some(step) = option("--keychain") {
        return net::try_keychain(&step);
    }
    // Trial only: how fast the model for drafts is on this Mac.
    if let Some(mails) = option("--draft-race") {
        return drafts::race(&mails);
    }
    if let Some(from) = option("--pages") {
        gallery::run(MainThreadMarker::new().expect("main runs on the main thread"), from.into(), option("--out").unwrap_or_default().into());
    }
    let mtm = MainThreadMarker::new().expect("main runs on the main thread");
    let trial = option("--data");
    if trial.is_none() && !quiet::on() {
        place::move_in(mtm);
    }
    if !quiet::on() {
        std::thread::spawn(load);
    }
    quiet::leave_old_number();
    let dir = trial.map_or_else(home, PathBuf::from);
    place::hold(&dir);
    place::clean(mtm, &dir);
    settings::open(&dir);
    measure::mark("program");
    if !quiet::on() {
        std::thread::spawn(tiles::warm);
    }
    // Until macOS knows the app, this thread is busy for some forty milliseconds, and the mail needs nothing of that.
    let opening = std::thread::spawn({
        let dir = dir.clone();
        move || {
            engine::haste(engine::Haste::Now);
            Mails::open(dir, START).map_err(|trouble| trouble.to_string())
        }
    });
    let app = NSApplication::sharedApplication(mtm);
    // An app in a bundle is one from the start, and telling macOS so again would take a trip to another program.
    if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    }
    // SAFETY: the usual way to make an object.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(mtm), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    measure::mark("known to macOS");
    let mut opened = opening.join().expect("the mail opens, or says why not");
    if let Err(trouble) = &opened {
        eprintln!("The mail cannot be opened: {trouble}");
        place::mend(mtm, &dir, trouble.contains("out of range"));
        opened = Mails::open(dir, START).map_err(|trouble| trouble.to_string());
    }
    let mails = opened.expect("a new folder can be opened");
    // The settings belong to this thread, so the names and colours of the accounts are put on here.
    mails.dress();
    measure::mark("mail opened");
    APART.set(settings::is_apart());
    MAILS.with(|m| m.set(mails).ok());
    dress();
    measure::mark("colours");
    if quiet::on() {
        measure::log("runs without a window");
    } else if has_accounts() && !settings::with(|settings| settings.opens_at_login) {
        show(mtm);
    }
    // Nobody opens a menu before there is a window, so the window comes first, with its first picture on the screen.
    if WINDOW.with(|w| w.get().is_some()) { later(100, menu) } else { menu() }
    // SAFETY: `covered:`, `keyed:`, `recoloured:`, `woke:` and `another:` exist above and take a notification. The delegate lives as long as the program.
    unsafe {
        for change in [
            NSWindowDidChangeOcclusionStateNotification, NSWindowWillCloseNotification, NSWindowDidMiniaturizeNotification, NSWindowDidDeminiaturizeNotification,
            NSApplicationDidHideNotification, NSApplicationDidUnhideNotification,
        ] {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&delegate, sel!(covered:), Some(change), None);
        }
        for change in [NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification] {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&delegate, sel!(keyed:), Some(change), None);
        }
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&delegate, sel!(recoloured:), Some(NSSystemColorsDidChangeNotification), None);
        NSWorkspace::sharedWorkspace().notificationCenter().addObserver_selector_name_object(&delegate, sel!(woke:), Some(NSWorkspaceDidWakeNotification), None);
        NSWorkspace::sharedWorkspace().notificationCenter().addObserver_selector_name_object(&delegate, sel!(another:), Some(NSWorkspaceDidActivateApplicationNotification), None);
    }
    app.run();
}
