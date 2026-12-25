//! The keys. Edison's set is the usual one, and the person can give every command keys of their own. Only Cmd-K is
//! different: it searches, as in most apps of today, and Cmd-Up alone goes to the folder before.
use std::cell::RefCell;
use std::time::{Duration, Instant};

use engine::index::{FLAGGED, UNREAD};
use engine::place::Folder;
use engine::worker::Event;
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags as Held, NSMenuItem, NSView};
use objc2_foundation::{NSObject, NSString};

use crate::composer::{self, Start};
use crate::deed::{self, Deed};
use crate::mails::{Place, START};
use crate::{settings, with_mails, with_window};

#[derive(Clone, Copy, PartialEq)]
pub enum What {
    New,
    Search,
    Undo,
    Refresh,
    Deed(Deed),
    Important(bool),
    Open,
    Back,
    Step(isize),
    Place(isize),
    /// The open mail goes on by one window full.
    Page(isize),
    /// The same for the list.
    Leaf(isize),
    /// The next place that has the words in the field for finding.
    Hit(isize),
    /// The list of all of these.
    Keys,
    Toggle,
    /// All, none, or the conversations that have this flag or do not have it.
    Select(Option<(u16, bool)>),
    None,
    Go(Folder),
    /// In the window for writing, by the name of the method there.
    Write(&'static str),
}

pub struct Key {
    pub group: &'static str,
    pub name: &'static str,
    /// Several ones with a comma between them, and keys that follow each other with a space.
    usual: &'static str,
    pub what: What,
}

/// Names of actions that are called otherwise now. Whoever gave one of them keys of their own keeps those.
const CALLED: [(&str, &str); 13] = [
    ("Get new emails", "Check for Mail"), ("Find in Thread", "Find in Conversation"), ("Return to thread list", "Return to the list"), ("Open selected thread", "Open the selected conversation"),
    ("Move to newer thread", "Newer conversation"), ("Move to older thread", "Older conversation"), ("Select thread", "Select the conversation"), ("Select all threads", "Select all"),
    ("Deselect all threads", "Deselect all"), ("Select all read threads", "Select all read conversations"), ("Select all unread threads", "Select all unread conversations"),
    ("Select all flagged threads", "Select all flagged conversations"), ("Select all unflagged threads", "Select all unflagged conversations"),
];

/// What an action from the settings is called today.
pub fn called(name: String) -> String {
    CALLED.iter().find(|one| one.0 == name).map_or(name, |one| one.1.into())
}

const fn key(group: &'static str, name: &'static str, usual: &'static str, what: What) -> Key {
    Key { group, name, usual, what }
}

pub const KEYS: [Key; 61] = [
    key("Application", "New Message", "c,d,cmd+n", What::New),
    key("Application", "Search", "/,cmd+k", What::Search),
    key("Application", "Undo", "cmd+z", What::Undo),
    key("Application", "Check for Mail", "shift+cmd+n", What::Refresh),
    key("Application", "Keyboard Shortcuts", "?", What::Keys),
    key("Actions", "Reply", "r,cmd+r", What::Deed(Deed::Reply)),
    key("Actions", "Reply All", "a,shift+cmd+r", What::Deed(Deed::ReplyAll)),
    key("Actions", "Forward", "f,shift+cmd+f", What::Deed(Deed::Forward)),
    key("Actions", "Archive", "ctrl+cmd+a", What::Deed(Deed::Archive)),
    key("Actions", "Trash", "backspace,delete", What::Deed(Deed::Trash)),
    key("Actions", "Flag", "cmd+s", What::Deed(Deed::Flag)),
    key("Actions", "Snooze", "z", What::Deed(Deed::Snooze)),
    key("Actions", "Change Labels", "l", What::Deed(Deed::Labels)),
    key("Actions", "Move to Folder", "shift+cmd+m", What::Deed(Deed::Move)),
    key("Actions", "Mark as Read or Unread", "I,_,shift+cmd+u", What::Deed(Deed::Read)),
    key("Actions", "Mark as Spam", "shift+cmd+j", What::Deed(Deed::Spam)),
    key("Actions", "Mark as Important", "+,=", What::Important(true)),
    key("Actions", "Mark as Not Important", "-", What::Important(false)),
    key("Actions", "Pin or Unpin", "", What::Deed(Deed::Pin)),
    key("Actions", "Print", "cmd+p", What::Deed(Deed::Print)),
    key("Actions", "Find in Conversation", "cmd+f", What::Deed(Deed::Find)),
    key("Actions", "Find Next", "cmd+g", What::Hit(1)),
    key("Actions", "Find Previous", "shift+cmd+g", What::Hit(-1)),
    key("Composer", "Send Message", "cmd+return", What::Write("sendMail:")),
    key("Composer", "Focus the To field", "shift+cmd+t", What::Write("goToTo:")),
    key("Composer", "Focus the Cc field", "shift+cmd+c", What::Write("goToCc:")),
    key("Composer", "Focus the Bcc field", "shift+cmd+b", What::Write("goToBcc:")),
    key("Composer", "Insert Link", "cmd+k", What::Write("makeLink:")),
    key("Composer", "Quote", "shift+cmd+9", What::Write("makeQuote:")),
    key("Composer", "Numbered List", "shift+cmd+7", What::Write("makeNumbers:")),
    key("Composer", "Bulleted List", "shift+cmd+8", What::Write("makeBullets:")),
    key("Composer", "Indent", "cmd+]", What::Write("moveIn:")),
    key("Composer", "Outdent", "cmd+[", What::Write("moveOut:")),
    key("Composer", "Underline", "cmd+u", What::Write("makeUnderlined:")),
    key("Composer", "Bold", "cmd+b", What::Write("makeBold:")),
    key("Composer", "Italic", "cmd+i", What::Write("makeItalic:")),
    key("Composer", "Paste without Style", "shift+cmd+v", What::Write("pastePlainly:")),
    key("Composer", "Attach File", "shift+cmd+a", What::Write("attachFiles:")),
    key("Navigation", "Return to the list", "escape,u", What::Back),
    key("Navigation", "Open the selected conversation", "return,o", What::Open),
    key("Navigation", "Newer conversation", "up,k", What::Step(-1)),
    key("Navigation", "Older conversation", "down,j", What::Step(1)),
    key("Navigation", "Scroll the message down", "space,pagedown", What::Page(1)),
    key("Navigation", "Scroll the message up", "shift+space,pageup", What::Page(-1)),
    key("Navigation", "Scroll the list down", "shift+pagedown", What::Leaf(1)),
    key("Navigation", "Scroll the list up", "shift+pageup", What::Leaf(-1)),
    key("Navigation", "Previous folder", "cmd+up", What::Place(-1)),
    key("Navigation", "Next folder", "cmd+down,cmd+j", What::Place(1)),
    key("Selection", "Select the conversation", "x", What::Toggle),
    key("Selection", "Select all", "* a", What::Select(None)),
    key("Selection", "Deselect all", "* n", What::None),
    key("Selection", "Select all read conversations", "* r", What::Select(Some((UNREAD, false)))),
    key("Selection", "Select all unread conversations", "* u", What::Select(Some((UNREAD, true)))),
    key("Selection", "Select all flagged conversations", "* s", What::Select(Some((FLAGGED, true)))),
    key("Selection", "Select all unflagged conversations", "* t", What::Select(Some((FLAGGED, false)))),
    key("Go to", "Go to Inbox", "g i", What::Go(Folder::Inbox)),
    key("Go to", "Go to Flagged", "g s", What::Go(Folder::Flagged)),
    key("Go to", "Go to Sent", "g t", What::Go(Folder::Sent)),
    key("Go to", "Go to Drafts", "g d", What::Go(Folder::Drafts)),
    key("Go to", "Go to Unread", "g u", What::Go(Folder::Unread)),
    key("Go to", "Go to Trash", "g x", What::Go(Folder::Trash)),
];

impl Key {
    /// The keys that count now.
    pub fn keys(&self) -> String {
        settings::with(|settings| settings.keys.get(self.name).cloned()).unwrap_or_else(|| self.usual.into())
    }

    pub fn usual(&self) -> &'static str {
        self.usual
    }
}

/// The keys of a command as they stand in a menu.
pub fn of(deed: Deed) -> String {
    KEYS.iter().find(|key| key.what == What::Deed(deed)).map(Key::keys).unwrap_or_default()
}

/// What was pressed, in the words of the table above. Empty for a modifier alone.
pub fn pressed(event: &NSEvent) -> String {
    let held = event.modifierFlags();
    let named = match event.keyCode() {
        36 | 76 => "return",
        51 => "backspace",
        53 => "escape",
        49 => "space",
        48 => "tab",
        116 => "pageup",
        117 => "delete",
        121 => "pagedown",
        123 => "left",
        124 => "right",
        125 => "down",
        126 => "up",
        _ => "",
    };
    let commanding = held.intersects(Held::Command | Held::Control | Held::Option);
    let typed = if commanding { event.charactersIgnoringModifiers().map(|typed| typed.to_string().to_lowercase()) } else { event.characters().map(|typed| typed.to_string()) };
    // With Shift held the signs over the numbers come, but a person thinks of the number.
    let typed = match (event.keyCode(), commanding) {
        (18, true) => "1".into(), (19, true) => "2".into(), (20, true) => "3".into(), (21, true) => "4".into(), (23, true) => "5".into(), (22, true) => "6".into(),
        (26, true) => "7".into(), (28, true) => "8".into(), (25, true) => "9".into(), (29, true) => "0".into(), (33, true) => "[".into(), (30, true) => "]".into(),
        _ => typed.unwrap_or_default(),
    };
    let typed = if named.is_empty() { typed } else { named.into() };
    if typed.is_empty() || typed.chars().any(char::is_control) {
        return String::new();
    }
    let mut out = String::new();
    for (flag, name) in [(Held::Control, "ctrl+"), (Held::Option, "opt+"), (Held::Shift, "shift+"), (Held::Command, "cmd+")] {
        if held.contains(flag) && (commanding || !named.is_empty()) {
            out += name;
        }
    }
    out + &typed
}

/// "⇧⌘R", "G then I".
pub fn words(keys: &str) -> String {
    let one = |key: &str| {
        let parts: Vec<&str> = if key.ends_with('+') { vec![key] } else { key.split('+').collect() };
        parts.iter().map(|part| match *part {
            "ctrl" => "\u{2303}".into(),
            "opt" => "\u{2325}".into(),
            "shift" => "\u{21e7}".into(),
            "cmd" => "\u{2318}".into(),
            "return" => "\u{21a9}".into(),
            "backspace" => "\u{232b}".into(),
            "delete" => "\u{2326}".into(),
            "escape" => "esc".into(),
            "space" => "Space".into(),
            "pageup" => "Page Up".into(),
            "pagedown" => "Page Down".into(),
            "up" => "\u{2191}".into(),
            "down" => "\u{2193}".into(),
            "left" => "\u{2190}".into(),
            "right" => "\u{2192}".into(),
            // A capital means that Shift is held.
            letter if letter.chars().all(|c| c.is_ascii_uppercase()) => format!("\u{21e7}{letter}"),
            other => other.to_uppercase(),
        }).collect::<String>()
    };
    keys.split(',').filter(|keys| !keys.is_empty()).map(|keys| keys.split(' ').map(one).collect::<Vec<_>>().join(" then ")).collect::<Vec<_>>().join(", ")
}

/// Puts the first keys with a command key into a menu item. The others work without the menu.
pub fn show(item: &NSMenuItem, keys: String) {
    let with_command = keys.split(',').find(|key| key.contains("cmd+")).unwrap_or_default();
    let mut held = Held::empty();
    let mut letter = "";
    for part in with_command.split('+') {
        match part {
            "ctrl" => held |= Held::Control,
            "opt" => held |= Held::Option,
            "shift" => held |= Held::Shift,
            "cmd" => held |= Held::Command,
            "return" => letter = "\r",
            "up" => letter = "\u{f700}",
            "down" => letter = "\u{f701}",
            other => letter = other,
        }
    }
    item.setKeyEquivalent(&NSString::from_str(letter));
    item.setKeyEquivalentModifierMask(held);
}

thread_local! {
    /// The first of two keys that follow each other.
    static BEFORE: RefCell<Option<(String, Instant)>> = const { RefCell::new(None) };
}

/// Finds the command for a key that was pressed, now or together with the one before it.
fn find(typed: &str, wanted: impl Fn(&What) -> bool) -> Option<What> {
    if typed.is_empty() {
        return None;
    }
    let two = BEFORE.take().filter(|(_, at)| at.elapsed() < Duration::from_secs(2)).map(|(before, _)| format!("{before} {typed}"));
    let all: Vec<_> = KEYS.iter().filter(|key| wanted(&key.what)).map(|key| (key.keys(), key.what)).collect();
    let of = |typed: &str| all.iter().find(|(keys, _)| keys.split(',').any(|one| one == typed)).map(|(_, what)| *what);
    let found = two.and_then(|two| of(&two)).or_else(|| of(typed));
    if found.is_none() && all.iter().any(|(keys, _)| keys.split(',').any(|one| one.split_once(' ').is_some_and(|(first, _)| first == typed))) {
        BEFORE.set(Some((typed.into(), Instant::now())));
    }
    found
}

/// A key in the list or in the reader. Says whether it was one of ours.
pub fn down(event: &NSEvent) -> bool {
    let typed = pressed(event);
    let found = find(&typed, |what| !matches!(what, What::Write(_)));
    if let Some(what) = found {
        run(what);
    }
    found.is_some() || BEFORE.with_borrow(|before| before.as_ref().is_some_and(|(first, _)| *first == typed))
}

/// The same in a window with a single conversation, where only what is done with it counts.
pub fn alone(event: &NSEvent) -> bool {
    let found = find(&pressed(event), |what| matches!(what, What::Deed(_) | What::New | What::Undo | What::Page(_) | What::Hit(_) | What::Keys));
    found.into_iter().for_each(run);
    found.is_some()
}

/// The method of the window for writing that belongs to a key.
pub fn writing(event: &NSEvent) -> Option<&'static str> {
    match find(&pressed(event), |what| matches!(what, What::Write(_)))? {
        What::Write(name) => Some(name),
        _ => None,
    }
}

/// Moves what stands in a scroll view by one window full. macOS does it, with the overlap and the motion that people know from other apps.
pub fn turn(view: &NSView, by: isize) {
    if let Some(scroll) = view.enclosingScrollView() {
        // SAFETY: a scroll view has both methods, and they take any sender or none.
        unsafe {
            let () = if by > 0 { msg_send![&scroll, pageDown: None::<&NSObject>] } else { msg_send![&scroll, pageUp: None::<&NSObject>] };
        }
    }
}

pub fn run(what: What) {
    match what {
        What::New => composer::open(Start::New),
        What::Search => with_window(|w| w.header.focus()),
        // First what the note under the list tells about, which can be a mail that is about to leave.
        What::Undo => if !crate::toast::undo() { with_mails(|mails| mails.tell(Event::Undo)) },
        What::Refresh => with_mails(|mails| mails.tell(Event::Check)),
        What::Deed(deed) => deed::run(deed, &deed::chosen()),
        What::Important(on) => {
            let chosen = deed::chosen();
            with_mails(|mails| if let Some(label) = mails.important(&chosen) {
                mails.act(&chosen, if on { engine::changes::Action::Label(label) } else { engine::changes::Action::Unlabel(label) });
            });
        }
        What::Open => with_window(|w| w.list.open_chosen()),
        What::Back => with_window(|w| {
            if w.back_to_list() {
                return;
            }
            if !w.list.clear() && !w.header.typed().is_empty() {
                w.header.search("");
            }
            w.window.makeFirstResponder(Some(&w.list));
        }),
        What::Step(by) => with_window(|w| w.list.step(by)),
        What::Place(by) => with_window(|w| w.places.step(by)),
        What::Page(by) if crate::subs::is_shown() && crate::reader::front().is_none() => crate::subs::turn(by),
        What::Page(by) => crate::reader::with_front(|reader| turn(&reader.paper, by)),
        What::Leaf(by) => with_window(|w| turn(&w.list, by)),
        What::Hit(by) => crate::reader::with_front(|reader| reader.seek_next(by)),
        What::Keys => {
            if let Some(mtm) = MainThreadMarker::new() {
                // SAFETY: the delegate has this method, and it takes any sender or none.
                _ = unsafe { NSApplication::sharedApplication(mtm).sendAction_to_from(sel!(showKeys:), None, None) };
            }
        }
        What::Toggle => with_window(|w| w.list.toggle_open()),
        What::Select(which) => with_window(|w| w.list.select(which)),
        What::None => with_window(|w| _ = w.list.clear()),
        What::Go(folder) => with_window(|w| {
            let account = w.place().account;
            let gathered = folder == Folder::Inbox || Folder::GATHERED.contains(&folder);
            // Without an open account the folders that all accounts have together are meant, and the first account for the others.
            let mut first = None;
            with_mails(|mails| first = mails.accounts.borrow().first().map(|own| own.id));
            let place = if account.is_none() && gathered { Place { folder, ..START } } else { Place { account: account.or(first), folder } };
            w.places.choose(place);
        }),
        What::Write(_) => {}
    }
}
