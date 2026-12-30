//! `--tour <folder>`: the program presses its own controls, looks whether each did what it should, also at the invented Gmail, and takes pictures
//! of its own windows. It never touches real mail: without `--data` and `--keys` it does not start. What only a hand can do, such as dragging,
//! is not in it.
use std::cell::Cell;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use dispatch2::DispatchQueue;
use engine::imap::find::Why;
use engine::place::Folder;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{NSAccessibility, NSApplication, NSButton, NSEvent, NSEventModifierFlags as Held, NSEventType, NSMenu, NSSplitViewController, NSTextField, NSToolbarItem, NSView, NSWindow};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use serde_json::{Value, json};

use crate::button::Button;
use crate::composer::{self, Start};
use crate::deed::Deed;
use crate::keys::{self, What};
use crate::prefs::{self, Tab};
use crate::mails::{Place, START};
use crate::paper::Press;
use crate::sidebar::first;
use crate::{measure, reader, settings, with_window};

mod album;

#[derive(Clone, Copy)]
enum Good {
    /// Something in our own windows.
    Here(fn() -> bool),
    /// The same, where servers have to answer first.
    Late(fn() -> bool),
    /// What Gmail has now, beside what it had before.
    Gmail(fn(&Value, &Value) -> bool),
    /// What Gmail has now, beside what it had before the step ahead of this one. It can be there before this one begins.
    Since(fn(&Value, &Value) -> bool),
}
use Good::{Gmail, Here, Late, Since};

/// The window that is photographed.
#[derive(Clone, Copy)]
enum Of {
    Main,
    Front,
    /// The sheet together with the window that it hangs on.
    Both,
    Nothing,
}
use Of::{Both, Front, Main, Nothing};

const PAGES: [(&str, Tab); 13] = [
    ("general", Tab::General), ("notifications", Tab::Notifications), ("labels", Tab::Labels), ("accounts", Tab::Accounts), ("appearance", Tab::Appearance), ("actions", Tab::Actions),
    ("shortcuts", Tab::Shortcuts), ("signatures", Tab::Signatures), ("templates", Tab::Templates), ("snooze", Tab::Snooze), ("schedule", Tab::Schedule), ("blocked", Tab::Blocked), ("rules", Tab::Rules),
];

fn app() -> Retained<NSApplication> {
    NSApplication::sharedApplication(MainThreadMarker::new().expect("steps run on the main thread"))
}

pub fn front() -> Option<Retained<NSWindow>> {
    app().keyWindow()
}

/// Whether the window in front is another one than the one with the list.
fn other() -> bool {
    let mut other = false;
    with_window(|w| other = front().is_some_and(|front| front != w.window));
    other
}

fn chosen() -> usize {
    let mut count = 0;
    with_window(|w| count = w.list.meant().len());
    count
}

pub fn mails() -> Vec<u32> {
    let mut mails = vec![];
    with_window(|w| mails = w.list.meant());
    mails
}

pub fn sheet() -> Option<Retained<NSWindow>> {
    let mut sheet = None;
    with_window(|w| sheet = w.window.attachedSheet());
    sheet.or_else(|| app().windows().to_vec().iter().filter(|window| window.isVisible()).find_map(|window| window.attachedSheet()))
}

/// Presses a button of the toolbar of the window in front.
pub fn press(name: &str) {
    let mut done = false;
    with_window(|w| done = front().is_some_and(|window| window == w.window) && w.header.press(name));
    if done {
        return;
    }
    let items = front().and_then(|window| window.toolbar()).map(|bar| bar.items().to_vec()).unwrap_or_default();
    let item = items.into_iter().find(|item: &Retained<NSToolbarItem>| item.label().to_string() == name && item.isEnabled());
    if let Some(item) = item && let Some(action) = item.action() {
        // SAFETY: the item knows its own target, and the action takes the item.
        unsafe { app().sendAction_to_from(action, item.target().as_deref(), Some(&item)) };
    }
}

/// A click on a row, as the mouse makes it.
pub fn click(row: usize, held: Held) {
    with_window(|w| tap(w.list.convertPoint_toView(w.list.middle(row), None), held));
}

/// The same on the page of the subscriptions, by the words on the button.
fn choose(words: &str) {
    crate::subs::find(words).into_iter().for_each(|at| tap(at, Held::empty()));
}

fn tap_all(at: Option<NSPoint>) {
    at.into_iter().for_each(|at| tap(at, Held::empty()));
}

/// The button that copies a code out of the open mail.
fn code() -> Option<NSPoint> {
    let mut at = None;
    reader::with_front(|reader| at = reader.paper.spot(|press| matches!(press, crate::paper::Press::Code(_))));
    at
}

/// Where a button of the open mail stands.
fn spot(is: fn(&Press) -> bool) -> Option<NSPoint> {
    let mut at = None;
    reader::with_front(|reader| at = reader.paper.spot(is));
    at
}

fn folds() -> (Option<bool>, usize) {
    let mut folds = (None, 0);
    reader::with_front(|reader| folds = reader.paper.folds());
    folds
}

/// Clicks on a row as soon as the list is as it has to be for that.
fn once(ready: fn() -> bool, row: usize) {
    std::thread::spawn(move || {
        let since = Instant::now();
        while !there(ready) && since.elapsed() < Duration::from_secs(12) {
            std::thread::sleep(Duration::from_millis(60));
        }
        there(move || click(row, Held::empty()));
    });
}

/// The first row ends with a mail of the person's own.
fn mine() -> bool {
    let mut mine = false;
    with_window(|w| crate::with_mails(|all| mine = w.list.mail(0).is_some_and(|mail| all.is_mine(mail))));
    mine
}

/// Looks for these words and opens the first mail that has them.
fn first_of(words: &'static str) {
    with_window(|w| w.header.search(words));
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(400));
        there(|| click(0, Held::empty()));
    });
}

/// The button that takes back what was just done, in the note over the lower edge.
fn undo() -> Option<Retained<Button>> {
    fn of(view: &NSView) -> Option<Retained<Button>> {
        view.subviews().to_vec().into_iter().find_map(|one| match one.downcast::<Button>() {
            Ok(button) => Some(button).filter(|button| button.words() == "Undo"),
            Err(one) => of(&one),
        })
    }
    of(&*crate::toast::window()?.contentView()?)
}

/// How much of the list lies above what can be seen.
fn above() -> f64 {
    let mut above = 0.0;
    with_window(|w| above = w.list.visibleRect().origin.y);
    above
}

/// Presses the main button of the sheet.
fn answer_first() {
    // SAFETY: a click by hand comes with nobody too.
    sheet().and_then(|sheet| sheet.defaultButtonCell()).inspect(|button| unsafe { button.performClick(None) });
}

/// The button of the open mail that leaves its list.
fn leaves() -> Option<NSPoint> {
    let mut at = None;
    reader::with_front(|reader| at = reader.paper.spot(|press| matches!(press, crate::paper::Press::Leave(_))));
    at
}

/// The button of the open mail that blocks its sender.
fn blocks() -> Option<NSPoint> {
    let mut at = None;
    reader::with_front(|reader| at = reader.paper.spot(|press| matches!(press, crate::paper::Press::Block(_))));
    at
}

/// How many files of the open mail are shown over its text.
fn files() -> usize {
    let mut shown = None;
    reader::with_front(|reader| shown = reader.paper.files_first());
    shown.unwrap_or(0)
}

/// An invented photo of a plate on a table, as the simplest file that has dots: a bitmap.
fn plate(n: usize) -> Vec<u8> {
    let food = [[60, 170, 90], [40, 90, 220], [50, 190, 240], [150, 80, 170]][n % 4];
    let mut out = b"BM".to_vec();
    out.extend([54_u32 + 160 * 120 * 3, 0, 54, 40, 160, 120].iter().flat_map(|number| number.to_le_bytes()));
    out.extend([1, 0, 24, 0]);
    out.extend([0; 24]);
    for y in 0..120_i32 {
        for x in 0..160_i32 {
            let far = (x - 80).pow(2) + (y - 60).pow(2);
            out.extend(if far < 900 { food } else if far < 2500 { [240, 244, 246] } else { [58, 92, 140] });
        }
    }
    out
}

fn photos() -> usize {
    let mut shown = 0;
    reader::with_front(|reader| shown = reader.paper.photos_shown());
    shown
}

fn people() -> (usize, bool) {
    let mut shown = (0, false);
    reader::with_front(|reader| shown = reader.paper.people_shown());
    shown
}

/// Whether something in the open mail came out or went back like a drawer, at least so many times. Under Reduce Motion nothing does.
fn drawn_out(least: usize) -> bool {
    let mut count = 0;
    reader::with_front(|reader| count = reader.paper.drawn_out());
    count >= least || crate::touch::is_still()
}

/// The button that shows all files of the open mail.
fn more_files() -> Option<NSPoint> {
    let mut at = None;
    reader::with_front(|reader| at = reader.paper.spot(|press| matches!(press, crate::paper::Press::Files(_))));
    at
}

/// The button that asks for the text of the open mail once more.
fn again() -> Option<NSPoint> {
    let mut at = None;
    reader::with_front(|reader| at = reader.paper.spot(|press| matches!(press, crate::paper::Press::Again(_))));
    at
}

/// Opens one mail after the other until there is one whose list can be left.
fn first_list() {
    with_window(|w| { w.header.search(""); w.places.choose(START); });
    std::thread::spawn(|| {
        for row in 0..12 {
            std::thread::sleep(Duration::from_millis(400));
            // After the first one that fits this is over. The steps that follow open mails of their own.
            if there(move || leaves().map(|_| ()).or_else(|| { click(row, Held::empty()); None }).is_some()) {
                return;
            }
        }
    });
}

/// The button that accepts the invitation in the open mail.
fn coming() -> Option<NSPoint> {
    let mut at = None;
    reader::with_front(|reader| at = reader.paper.spot(|press| matches!(press, crate::paper::Press::Answer(_, engine::invite::Said::Yes))));
    at
}

/// Whether there is one rule, and it is like this.
fn rule(is: fn(&settings::Rule) -> bool) -> bool {
    settings::with(|settings| matches!(&settings.rules[..], [one] if is(one)))
}

const DRAFTS: crate::mails::Place = crate::mails::Place { account: None, folder: engine::place::Folder::Drafts };
const UNREAD: crate::mails::Place = crate::mails::Place { account: None, folder: engine::place::Folder::Unread };

/// Whether Unread lists as many lines as its number says, and an Inbox has no number.
fn numbers() -> bool {
    let mut fits = false;
    with_window(|w| fits = w.place() == UNREAD && w.list.len() > 0 && w.places.number(UNREAD) == Some(w.list.len() as u32) && w.places.number(START).is_none());
    fits
}

/// Whether the first file of the open mail is on this Mac, and its card says so.
fn is_here() -> bool {
    mails().first().is_some_and(|mail| crate::files::stage(*mail, 0).0 == crate::files::Stage::Here)
}

/// The button that ends the wait for an answer to the open mail.
fn reminder() -> Option<NSPoint> {
    let mut at = None;
    reader::with_front(|reader| at = reader.paper.spot(|press| matches!(press, crate::paper::Press::Unremind(_))));
    at
}

fn copied() -> String {
    // SAFETY: the name is one that AppKit exports.
    objc2_app_kit::NSPasteboard::generalPasteboard().stringForType(unsafe { objc2_app_kit::NSPasteboardTypeString }).map_or_else(String::new, |text| text.to_string())
}

fn tap(at: NSPoint, held: Held) {
    with_window(|w| {
        for kind in [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] {
            let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind, at, held, 0.0, w.window.windowNumber(), None, 0, 1, 1.0,
            );
            event.inspect(|event| w.window.sendEvent(event));
        }
    });
}

/// A key with Command, which the menu bar answers.
fn command(letter: &str) {
    let text = NSString::from_str(letter);
    let number = front().map_or(0, |window| window.windowNumber());
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown, objc2_foundation::NSPoint::new(0.0, 0.0), Held::Command, 0.0, number, None, &text, &text, false, 0,
    );
    if let (Some(menu), Some(event)) = (app().mainMenu(), event) {
        menu.performKeyEquivalent(&event);
    }
}

/// A key without a letter, for whatever has the keys in the main window.
fn key(code: u16) {
    with_window(|w| {
        let none = NSString::new();
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, NSPoint::new(0.0, 0.0), Held::empty(), 0.0, w.window.windowNumber(), None, &none, &none, false, code,
        );
        event.inspect(|event| w.window.sendEvent(event));
    });
}

pub fn typed(text: &str) {
    if let Some(there) = front().and_then(|window| window.firstResponder()) && there.respondsToSelector(sel!(insertText:)) {
        // SAFETY: it said that it has the method, which takes a string.
        let () = unsafe { msg_send![&there, insertText: &*NSString::from_str(text)] };
    }
}

fn shut() {
    if let Some(sheet) = sheet() {
        sheet.sheetParent().inspect(|window| window.endSheet(&sheet));
    } else if other() {
        front().inspect(|window| window.performClose(None));
    }
}

fn theme(name: &str) {
    settings::change(|settings| settings.theme = name.into());
    crate::settle();
}

/// How many mails at Gmail have this label.
fn have(all: &Value, label: &str) -> usize {
    let accounts = all.as_array().into_iter().flatten();
    accounts.flat_map(|one| one["mails"].as_array().into_iter().flatten()).filter(|mail| mail["labels"].as_array().is_some_and(|labels| labels.iter().any(|one| one == label))).count()
}

fn all(gmail: &Value) -> usize {
    gmail.as_array().into_iter().flatten().filter_map(|one| Some(one["mails"].as_array()?.len())).sum()
}

thread_local! {
    static TWO: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
    static FILM: Cell<Option<(usize, u128)>> = const { Cell::new(None) };
}

/// Puts one mail away, and flags another one a moment later.
fn away_and_flag() {
    let mut mails = vec![];
    with_window(|w| mails = (3..12).filter_map(|n| w.list.mail(n)).collect());
    let flags = |mail: u32| { let mut flags = 0; crate::with_mails(|all| flags = all.flags(&[mail]).0); flags };
    let mut two = mails.into_iter().filter(|mail| flags(*mail) & (engine::index::INBOX | engine::index::FLAGGED) == engine::index::INBOX);
    let (Some(first), Some(second)) = (two.next(), two.next()) else { return };
    TWO.set((first, second));
    crate::deed::act(&[first], engine::changes::Action::Archive);
    crate::later(500, || crate::deed::act(&[TWO.get().1], engine::changes::Action::Flag));
}

/// Whether the first one is in the Inbox, and whether the second one has its flag.
fn marks() -> (bool, bool) {
    let ((first, second), mut marks) = (TWO.get(), (false, false));
    crate::with_mails(|all| marks = (all.flags(&[first]).0 & engine::index::INBOX != 0, all.flags(&[second]).0 & engine::index::FLAGGED != 0));
    marks
}

/// Drops a file on the answer that no mail service takes. Nothing of it is on the disk but its size.
fn film() {
    let path = std::env::temp_dir().join("Film.mov");
    if std::fs::File::create(&path).and_then(|file| file.set_len(3 << 30)).is_err() {
        return;
    }
    let began = Instant::now();
    let files = composer::drop_file(&path);
    // With the question that comes up, and that takes a tenth of a second by itself. To read the film takes many times longer.
    FILM.set(Some((files, began.elapsed().as_millis())));
    println!("film: {files} files, {} ms", began.elapsed().as_millis());
    let _ = std::fs::remove_file(&path);
}

/// Whether nobody has read the open conversation, as the list shows it.
fn unread() -> Option<bool> {
    let mut is = None;
    with_window(|w| if let Some(mail) = w.list.meant().first() {
        crate::with_mails(|mails| is = Some(mails.flags(&[*mail]).0 & engine::index::UNREAD != 0));
    });
    is
}

fn sent(all: &Value) -> u64 {
    all.as_array().into_iter().flatten().filter_map(|one| one["sent"].as_u64()).sum()
}

type Step = (&'static str, fn(), Good, Of);

/// Logos of the shops in the invented mail. Nobody has them on the internet.
fn logos() {
    const ALL: [(&str, &str, &str); 6] = [
        ("harbor.goods", "harborgoods", r##"<rect width="64" height="64" fill="#0b4f6c"/><path d="M32 12v34M22 22h20M14 36c2 12 10 16 18 16s16-4 18-16" fill="none" stroke="#fff" stroke-width="5" stroke-linecap="round"/>"##),
        ("fern.and.pine", "fernandpine", r##"<path d="M32 6l14 20h-8l12 17H36v13h-8V43H14l12-17h-8z" fill="#2f7d4f"/>"##),
        ("old.mill.events", "oldmill", r##"<rect width="64" height="64" fill="#f3b23c"/><path d="M32 32L12 20l6-6zM32 32l12-20 6 6zM32 32l20 12-6 6zM32 32L20 52l-6-6z" fill="#5a2d0c"/>"##),
        ("northlane.print", "northlane", r##"<rect width="64" height="64" fill="#e5484d"/><path d="M20 46V18l24 28V18" fill="none" stroke="#fff" stroke-width="7" stroke-linejoin="round" stroke-linecap="round"/>"##),
        ("the.sunday.table", "", r##"<circle cx="32" cy="32" r="20" fill="#ff7a59"/><path d="M12 32h40" stroke="#fff" stroke-width="5"/>"##),
        ("paper.and.ink", "", r##"<path d="M32 8c12 16 16 22 16 30a16 16 0 0 1-32 0c0-8 4-14 16-30z" fill="#1d2a6d"/>"##),
    ];
    for (name, place, shape) in ALL {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">{shape}</svg>"#);
        let own = (!place.is_empty()).then(|| format!("{place}.example"));
        for whose in ["mail", "post", "office"].map(|end| format!("{name}@{end}.example")).into_iter().chain(own) {
            crate::faces::invent(&whose, svg.as_bytes());
        }
    }
    crate::faced(&|_| true);
}

fn star(mail: Option<u32>, action: engine::changes::Action) {
    // A moment later, when nobody has the list any more.
    crate::later(50, move || crate::deed::act(&mail.into_iter().collect::<Vec<_>>(), action));
}

fn swiping() -> (bool, bool) {
    let mut now = (false, false);
    with_window(|w| now = w.list.swiping());
    now
}

const STEPS: [Step; 218] = [
    ("start", || (), Here(|| { let mut any = false; with_window(|w| any = w.list.len() > 10); any }), Main),
    ("logos beside those who have one", logos, Here(|| crate::faces::face("harbor.goods@post.example", true).is_some() && crate::faces::face("harbor.goods@post.example", false).is_none()), Main),
    ("each row says how its mail begins", || (), Here(|| { let mut all = false; with_window(|w| { let rows = w.list.beginnings(); all = rows.len() > 3 && rows.iter().all(|row| !row.is_empty()); }); all }), Main),
    ("a click opens a mail in a window behind", || { _ = std::process::Command::new("open").args(["-a", "Finder"]).status(); once(|| !app().isActive(), 1); }, Late(|| !app().isActive() && { let mut open = false; with_window(|w| open = reader::open_in(&w.window).is_some() && w.list.mail(1).is_some_and(|mail| mails() == [mail])); open }), Main),
    ("a click opens a mail", || click(1, Held::empty()), Here(|| { let mut open = false; with_window(|w| open = reader::open_in(&w.window).is_some()); open }), Main),
    ("a flag with its key", || command("s"), Gmail(|before, now| have(now, "STARRED") != have(before, "STARRED")), Nothing),
    ("one away and another with a flag", away_and_flag, Here(|| marks() == (false, true) && undo().is_some()), Main),
    ("its own Undo brings the first one back", || _ = undo().inspect(|button| _ = button.accessibilityPerformPress()), Here(|| marks() == (true, true)), Main),
    ("the key for Undo takes the flag", || keys::run(What::Undo), Here(|| marks() == (true, false)), Nothing),
    ("three picked", || { click(2, Held::Command); click(3, Held::Command); }, Here(|| chosen() == 3), Main),
    ("trash in the toolbar", || press("Trash"), Gmail(|before, now| have(now, "TRASH") >= have(before, "TRASH") + 3), Main),
    // SAFETY: `undo:` takes any sender or none.
    ("taken back", || _ = unsafe { app().sendAction_to_from(sel!(undo:), None, None) }, Gmail(|before, now| have(now, "TRASH") < have(before, "TRASH")), Nothing),
    // Opening a mail marks it as read a moment later, so the button waits for that.
    ("a read mail is open", || click(0, Held::empty()), Here(|| unread() == Some(false)), Nothing),
    ("unread in the toolbar", || press("Mark as Read or Unread"), Gmail(|before, now| have(now, "UNREAD") > have(before, "UNREAD") && there(unread) == Some(true)), Main),
    ("reply in the toolbar", || { click(4, Held::empty()); press("Reply"); }, Here(other), Nothing),
    ("words in the reply", || typed("Thank you, this is the tour."), Here(other), Front),
    ("send and think again", || press("Send"), Here(|| !other() && undo().is_some()), Main),
    ("the sending taken back", || _ = undo().inspect(|button| _ = button.accessibilityPerformPress()), Here(other), Front),
    ("sent once more", || press("Send"), Here(|| !other() && undo().is_some()), Nothing),
    ("taken back with its key", || command("z"), Here(other), Nothing),
    ("send in the toolbar", || press("Send"), Gmail(|before, now| sent(now) > sent(before)), Main),
    // Gmail's answer has to be here before the conversation ends with the person's own mail. It is the newest one then.
    ("the reply is here", || once(mine, 0), Late(|| mine() && { let mut open = false; with_window(|w| open = w.list.mail(0).is_some_and(|mail| mails() == [mail])); open }), Nothing),
    ("when nobody answers", || crate::deed::run(Deed::Remind, &mails()), Here(|| sheet().is_some()), Front),
    ("not yet", shut, Here(|| sheet().is_none()), Nothing),
    ("a reminder", || crate::deed::act(&mails(), engine::changes::Action::Remind(crate::deed::answer_times()[1].2)), Here(|| reminder().is_some()), Main),
    ("no reminder", || tap_all(reminder()), Here(|| reminder().is_none()), Nothing),
    ("a swipe while the list changes", || with_window(|w| { w.list.pulled(2, 125.0); star(w.list.mail(0), engine::changes::Action::Flag); }), Late(|| swiping() == (true, true)), Main),
    ("the swipe is over", || with_window(|w| { w.list.pulled(2, -125.0); star(w.list.mail(0), engine::changes::Action::Unflag); }), Late(|| swiping() == (false, false)), Main),
    ("an answer with notes", || { crate::drafts::stand_in(); if let Some(mail) = mails().first() { composer::open(Start::Answer(*mail, false)) } typed("thursday 3pm ok"); }, Here(|| composer::in_front().0.contains("3pm")), Front),
    ("the model writes", || press("Draft Reply"), Here(|| composer::in_front().1), Front),
    ("the draft is there", || (), Late(|| { let (text, writes) = composer::in_front(); !writes && text.contains("See you then.") }), Front),
    ("the notes come back", || _ = unsafe { app().sendAction_to_from(sel!(undo:), None, None) }, Here(|| composer::in_front().0.contains("3pm")), Nothing),
    ("the answer goes away", || press("Delete"), Here(|| !other()), Nothing),
    ("a new mail", || composer::open(Start::New), Here(other), Nothing),
    ("somebody to write to", || typed("somebody@mail.example, "), Here(other), Front),
    ("photos in a new mail", || {
        let file = |name: &str| std::env::temp_dir().join(name);
        let photos: Vec<_> = (1..=5).map(|at| file(&format!("Table {at:02}.bmp"))).collect();
        let done = photos.iter().enumerate().all(|(at, path)| std::fs::write(path, plate(at)).is_ok()) && std::fs::write(file("Prices for spring.pdf"), "An invented file.").is_ok();
        if done {
            composer::attach(&[photos, vec![file("Prices for spring.pdf")]].concat());
        }
    }, Here(|| composer::photos() == 5), Front),
    ("the new mail goes away", || press("Delete"), Here(|| !other()), Front),
    ("find in the mail", || { click(1, Held::empty()); keys::run(What::Deed(Deed::Find)); typed("the"); }, Here(|| true), Main),
    ("the next place with the word", || keys::run(What::Hit(1)), Here(|| true), Main),
    ("find ends", || reader::with_front(|reader| reader.stop_seeking()), Here(|| true), Nothing),
    ("the list goes on by a page", || keys::run(What::Leaf(1)), Here(|| above() > 100.0), Main),
    ("the list goes back", || keys::run(What::Leaf(-1)), Here(|| above() < 1.0), Nothing),
    ("a window of its own", || crate::deed::run(Deed::Popout, &mails()), Here(|| reader::all().len() == 2 && other()), Front),
    ("it closes", shut, Here(|| reader::all().len() == 1), Nothing),
    ("snooze", || crate::deed::run(Deed::Snooze, &mails()), Here(|| sheet().is_some()), Front),
    ("no snooze", shut, Here(|| sheet().is_none()), Nothing),
    ("labels", || crate::deed::run(Deed::Labels, &mails()), Here(|| sheet().is_some()), Front),
    ("no labels", shut, Here(|| sheet().is_none()), Nothing),
    ("search", || with_window(|w| { w.header.focus(); w.header.search("invoice"); }), Here(|| { let mut any = false; with_window(|w| any = w.header.typed() == "invoice"); any }), Main),
    ("search ends", || with_window(|w| w.header.search("")), Here(|| { let mut any = false; with_window(|w| any = w.list.len() > 10); any }), Nothing),
    ("nobody fits", || with_window(|w| w.header.search("zzqqxx")), Here(crate::blank::is_shown), Main),
    ("search ends again", || with_window(|w| w.header.search("")), Here(|| !crate::blank::is_shown()), Nothing),
    ("false senders found", || with_window(|w| w.header.search("limited")), Here(|| { let mut few = false; with_window(|w| few = (1..5).contains(&(w.list.len() - w.list.alike()))); few }), Nothing),
    ("a false sender", || click(0, Held::empty()), Here(|| { let mut warns = false; reader::with_front(|reader| warns = reader.paper.warns()); warns }), Main),
    ("block a false sender", || tap_all(blocks()), Here(|| sheet().is_some()), Front),
    ("not blocked", shut, Here(|| sheet().is_none()), Nothing),
    ("a borrowed address", || { with_window(|w| w.header.search("new bank details")); std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(400)); there(|| click(0, Held::empty())); }); }, Here(|| { let mut warns = false; reader::with_front(|reader| warns = reader.paper.warns()); warns }), Main),
    ("two mails with a logo", || { with_window(|w| w.header.search("delivery note ready")); std::thread::spawn(|| [2, 1].into_iter().for_each(|row| { std::thread::sleep(Duration::from_millis(500)); there(move || click(row, Held::empty())); })); }, Here(|| { let mut open = false; reader::with_front(|reader| open = reader.paper.title().starts_with("Delivery note 2")); open }), Nothing),
    // The logo of the mail before it has to be seen first.
    ("the logo of somebody else", || _ = std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(800)); there(|| click(0, Held::empty())); }), Here(|| { let mut warns = false; reader::with_front(|reader| warns = reader.paper.warns()); warns }), Main),
    ("everybody in the mail comes out", || { first_of("front door"); crate::later(1_500, || { crate::fold::hold(Some(0.06)); tap_all(spot(|press| matches!(press, Press::To(_)))); }); }, Here(|| people() == (15, true) && drawn_out(1)), Main),
    ("everybody in the mail", || { crate::fold::hold(None); reader::with_front(|reader| reader.paper.arrive()); }, Here(|| people() == (15, true)), Main),
    ("one line of names again", || tap_all(spot(|press| matches!(press, Press::To(_)))), Here(|| people().0 == 0 && drawn_out(2)), Nothing),
    ("the older mail is left out", || first_of("front door"), Here(|| folds() == (Some(true), 1)), Main),
    ("the older mail is there", || tap_all(spot(|press| matches!(press, Press::Older(_)))), Here(|| folds().0 == Some(false) && drawn_out(3)), Main),
    ("the older mail is left out again", || tap_all(spot(|press| matches!(press, Press::Older(_)))), Here(|| folds().0 == Some(true) && drawn_out(4)), Nothing),
    ("what the crossed-out eye means", || tap_all(spot(|press| matches!(press, Press::Counted(_)))), Here(|| spot(|press| matches!(press, Press::Counted(_))).is_some()), Main),
    ("no notifications from a sender", || crate::deed::mute("olaf@painters.example"), Here(|| settings::with(|settings| settings.muted == ["olaf@painters.example"])), Main),
    ("the muted senders", || prefs::open(Tab::Notifications, None), Here(|| other()), Front),
    ("notifications from them again", || { shut(); crate::deed::mute("olaf@painters.example"); }, Here(|| settings::with(|settings| settings.muted.is_empty())), Nothing),
    ("a mail with a code", || { with_window(|w| w.header.search("harbor bank")); std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(400)); there(|| click(0, Held::empty())); }); }, Here(|| code().is_some()), Main),
    ("copy the code", || tap_all(code()), Here(|| copied() == "482913"), Main),
    ("files over the text", || first_of("winter menu"), Here(|| (1..14).contains(&files()) && more_files().is_some()), Main),
    ("photos on their cards", || (), Here(|| (1..14).contains(&photos())), Main),
    ("all of the files", || tap_all(more_files()), Here(|| files() == 14 && drawn_out(5)), Main),
    ("a card in the list", || with_window(|w| tap_all(w.list.first_card(0))), Here(|| crate::files::looks() && is_here()), Main),
    ("the preview closed", crate::files::stop_looking, Here(|| !crate::files::looks()), Nothing),
    ("an answer to everybody", || press("Reply All"), Here(other), Front),
    // SAFETY: `goToBcc:` takes any sender or none.
    ("a line for Bcc", || _ = unsafe { app().sendAction_to_from(sel!(goToBcc:), None, None) }, Here(|| composer::heads()[2]), Front),
    ("the original message comes out", || { crate::fold::hold(Some(0.06)); older("Show Original Message"); }, Here(|| older_says("Hide Original Message")), Front),
    ("the original message", || { crate::fold::hold(None); composer::arrive(); }, Here(|| older_says("Hide Original Message") && older_says("Edit")), Front),
    ("the original message hidden", || older("Hide Original Message"), Here(|| older_says("Show Original Message") && !older_says("Edit")), Front),
    ("the original message again", || older("Show Original Message"), Here(|| older_says("Edit")), Front),
    ("it becomes text", || older("Edit"), Here(|| composer::in_front().0.contains("wrote:") && !older_says("Hide Original Message") && (100.0..300.0).contains(&composer::text_height())), Front),
    // SAFETY: `undo:` takes any sender or none.
    ("it is as before", || _ = unsafe { app().sendAction_to_from(sel!(undo:), None, None) }, Here(|| !composer::in_front().0.contains("wrote:") && older_says("Edit")), Front),
    ("a film of three gigabytes is refused at once", film, Here(|| FILM.get().is_some_and(|(files, took)| files == 0 && took < 300) && sheet().is_some()), Front),
    ("the answer closed", || { shut(); crate::later(500, shut); }, Here(|| !other()), Nothing),
    ("an answer that is not finished", || { press("Reply All"); typed("I would take numbers four to seven."); }, Here(|| composer::in_front().0.contains("four to seven")), Nothing),
    ("the draft is in the list at once", shut, Here(|| { let mut row = false; with_window(|w| row = w.list.has_draft()); row && spot(|press| matches!(press, Press::Discard(_))).is_some() }), Main),
    ("it is a draft at Gmail", || (), Since(|before, now| have(now, "DRAFT") > have(before, "DRAFT")), Nothing),
    ("a draft in its conversation", || (), Late(|| spot(|press| matches!(press, Press::Discard(_))).is_some()), Main),
    ("all drafts", || with_window(|w| { w.header.search(""); w.places.choose(DRAFTS); }), Here(|| { let mut any = false; with_window(|w| any = w.place() == DRAFTS && w.list.len() > 0); any }), Main),
    ("the draft once more", || { with_window(|w| w.places.choose(START)); first_of("winter menu"); }, Late(|| spot(|press| matches!(press, Press::Discard(_))).is_some()), Nothing),
    ("the draft is deleted", || tap_all(spot(|press| matches!(press, Press::Discard(_)))), Here(|| spot(|press| matches!(press, Press::Discard(_))).is_none() && undo().is_some()), Main),
    ("it is gone at Gmail too", || (), Since(|before, now| have(now, "DRAFT") < have(before, "DRAFT")), Nothing),
    ("an answer that Gmail refuses", || { press("Reply"); typed("Everything stands on refused.example."); }, Here(|| composer::in_front().0.contains("refused.example")), Nothing),
    ("it was not sent", || press("Send"), Late(|| sheet().is_some()), Front),
    ("the word about it is gone", shut, Here(|| sheet().is_none() && composer::in_front().0.contains("refused.example")), Front),
    ("the window is closed", shut, Here(|| !other()), Nothing),
    ("a button for what was not sent", || (), Late(|| foot().is_some()), Main),
    ("the same in the dark", || theme("dark"), Here(|| crate::draw::themed(|t| t.dark)), Main),
    ("it opens again", || { theme("light"); with_window(|w| w.foot.press()); }, Here(|| sheet().is_some()), Front),
    ("with everything in it", shut, Here(|| sheet().is_none() && composer::in_front().0.contains("refused.example")), Front),
    ("it is thrown away", || press("Delete"), Late(|| !other() && foot().is_none()), Main),
    ("only unread has a number", || with_window(|w| { w.header.search(""); w.places.choose(UNREAD); }), Late(numbers), Main),
    ("all inboxes again", || with_window(|w| w.places.choose(START)), Here(|| { let mut back = false; with_window(|w| back = w.place() == START); back }), Nothing),
    ("an invitation", || first_of("spring catalog"), Here(|| coming().is_some()), Main),
    ("the person comes", || tap_all(coming()), Gmail(|before, now| sent(now) > sent(before)), Main),
    ("a canceled meeting", || first_of("walk-through"), Here(|| { let mut open = false; reader::with_front(|reader| open = reader.paper.title().starts_with("Canceled")); open && coming().is_none() }), Main),
    ("an old mail", || first_of("summer house"), Here(|| { let mut whole = false; reader::with_front(|reader| whole = reader.paper.title().starts_with("Lease") && reader.paper.is_whole()); whole }), Main),
    ("an old mail that does not come", || first_of("boat shed"), Here(|| again().is_some()), Main),
    ("no answer without its text", || press("Reply"), Here(|| sheet().is_some()), Front),
    ("the word about it is read", shut, Here(|| sheet().is_none()), Nothing),
    ("honest mail again", || with_window(|w| w.header.search("")), Here(|| !crate::blank::is_shown()), Nothing),
    ("an empty place", || with_window(|w| w.places.choose(Place { account: None, folder: Folder::Snoozed })), Here(crate::blank::is_shown), Main),
    ("back in the Inbox", || with_window(|w| w.places.choose(START)), Here(|| !crate::blank::is_shown()), Nothing),
    ("an account shows its folders", || with_window(|w| w.places.choose(first())), Here(|| unfolded().is_some_and(|folders| folders >= Folder::LISTED.len())), Main),
    ("its folders are folded away", || with_window(|w| { w.places.choose(first()); w.places.choose(START); }), Here(|| unfolded() == Some(0)), Nothing),
    ("a wider sidebar", || drag(330.0), Here(|| is_drawn(330.0)), Main),
    ("the narrowest sidebar", || drag(200.0), Here(|| is_drawn(200.0)), Main),
    ("the sidebar as it was", || drag(crate::sidebar::WIDTH), Here(|| is_drawn(crate::sidebar::WIDTH)), Nothing),
    ("check for mail", || keys::run(What::Refresh), Here(|| { let mut told = false; with_window(|w| told = w.header.told().contains("Updated")); told }), Main),
    ("search with its key", || command("k"), Here(|| { let mut typing = false; with_window(|w| typing = w.window.firstResponder().is_some_and(|one| one.downcast_ref::<objc2_app_kit::NSText>().is_some())); typing }), Main),
    ("words typed into the search", || typed("invoice"), Here(|| { let mut some = false; with_window(|w| some = (1..200).contains(&w.list.len()) && w.header.told().contains("result")); some }), Main),
    ("no words in the search", || with_window(|w| w.header.search("")), Here(|| { let mut any = false; with_window(|w| any = w.list.len() > 10); any }), Main),
    ("subscriptions", || with_window(|w| { w.window.makeFirstResponder(Some(&w.list)); w.places.choose(Place { account: None, folder: Folder::Subscriptions }); }), Here(|| crate::subs::find("Unsubscribe").is_some()), Main),
    ("auto-read", || tap_all(crate::subs::unread()), Gmail(|before, now| have(now, "UNREAD") < have(before, "UNREAD") && have(now, "INBOX") == have(before, "INBOX")), Main),
    ("one of the senders", || choose(""), Here(|| crate::subs::find("Archive").is_some()), Main),
    ("unsubscribe", || choose("Unsubscribe"), Gmail(|before, now| sent(now) > sent(before)), Main),
    ("the mail of a sender that can be left", first_list, Here(|| leaves().is_some()), Main),
    ("unsubscribe in the mail", || tap_all(leaves()), Late(|| { let mut left = false; reader::with_front(|reader| left = reader.paper.has_left()); left }), Main),
    ("subscriptions again", || with_window(|w| { w.header.search(""); w.places.choose(Place { account: None, folder: Folder::Subscriptions }); }), Here(|| crate::subs::find("Unsubscribe").is_some()), Nothing),
    ("another sender", || choose(""), Here(|| crate::subs::find("Archive").is_some()), Nothing),
    ("clear away", || choose("Archive"), Gmail(|before, now| have(now, "INBOX") < have(before, "INBOX") && have(now, "TRASH") == have(before, "TRASH")), Main),
    ("everybody again", || with_window(|w| w.header.search("")), Here(|| crate::subs::ring(3).is_some()), Nothing),
    ("two of them", || { tap_all(crate::subs::ring(0)); tap_all(crate::subs::ring(1)); }, Here(|| crate::subs::picked() == 2 && crate::subs::above("Unsubscribe").is_some()), Main),
    ("a range of them", || crate::subs::ring(3).into_iter().for_each(|at| tap(at, Held::Shift)), Here(|| crate::subs::picked() == 4), Nothing),
    ("nobody", || key(53), Here(|| crate::subs::picked() == 0), Main),
    ("all with the keys", || command("a"), Here(|| crate::subs::picked() > 4 && crate::subs::above("Deselect All").is_some()), Main),
    ("unsubscribe from all", || tap_all(crate::subs::above("Unsubscribe")), Here(|| sheet().is_some()), Front),
    ("they are asked", answer_first, Here(|| crate::subs::above("Unsubscribed").is_some() && sheet().is_none()), Main),
    ("what came of it", || {}, Late(|| crate::subs::above("Done").is_some()), Main),
    ("who needs the person", || tap_all(crate::subs::above("Needs You")), Here(|| crate::subs::find("Open Page").is_some()), Main),
    ("block instead", || choose("Block"), Here(|| sheet().is_some()), Front),
    ("it is blocked", answer_first, Here(|| crate::subs::find("Unblock").is_some()), Main),
    ("who was left", || tap_all(crate::subs::above("Unsubscribed")), Here(|| crate::subs::ring(1).is_some()), Main),
    ("who is blocked", || tap_all(crate::subs::above("Blocked")), Here(|| crate::subs::find("Unblock").is_some()), Main),
    ("not blocked any more", || choose("Unblock"), Here(|| crate::subs::find("Unblock").is_none()), Main),
    ("the ones that nobody reads", || tap_all(crate::subs::above("Never Read")), Here(crate::subs::is_shown), Main),
    ("the Inbox again", || with_window(|w| { w.header.search(""); w.places.choose(START); }), Here(|| crate::subs::find("").is_none()), Nothing),
    ("a rule for this sender", || { click(6, Held::empty()); crate::deed::run(Deed::Rule, &mails()); }, Here(|| other() && rule(|rule| !rule.from.is_empty() && !rule.on)), Front),
    ("what the rule does", || { prefs::press_on_page("Mark it as read"); prefs::press_on_page("Flag it"); }, Here(|| rule(|rule| rule.read && rule.flag)), Nothing),
    ("the rule works", || prefs::press_on_page("Use this rule"), Here(|| rule(|rule| rule.on)), Front),
    ("the rule and older mail", || prefs::press_on_page("Do It with These Now"), Here(|| front().is_some_and(|window| window.sheetParent().is_some())), Front),
    // SAFETY: a click by hand comes with nobody too.
    ("the rule did it", || _ = front().and_then(|sheet| sheet.defaultButtonCell()).inspect(|button| unsafe { button.performClick(None) }), Gmail(|before, now| have(now, "STARRED") > have(before, "STARRED")), Main),
    ("the rule taken back", || { shut(); keys::run(What::Undo); settings::change(|settings| settings.rules.clear()); crate::deed::tell_own_rules(); }, Gmail(|before, now| have(now, "STARRED") < have(before, "STARRED")), Nothing),
    ("mail of another app", || {
        let file = std::env::temp_dir().join("Old letters.mbox");
        let letter = |n: u32| format!("From x\nMessage-ID: <letter{n}@else.example>\nFrom: Marta Lind <marta@else.example>\nDate: Tue, {n} May 2018 09:30:00 +0200\nSubject: Letter {n} from Lisbon\nContent-Type: text/plain\n\nThe light here is wonderful.\n\n");
        if std::fs::write(&file, (1..=3).map(letter).collect::<String>()).is_ok() {
            crate::import::look(vec![file]);
        }
    }, Here(|| front().is_some_and(|window| window.sheetParent().is_some())), Front),
    // SAFETY: as above.
    ("it is imported", || _ = front().and_then(|sheet| sheet.defaultButtonCell()).inspect(|button| unsafe { button.performClick(None) }), Gmail(|before, now| all(now) >= all(before) + 3), Main),
    ("mark all as read", || with_window(|w| crate::read_all(w.place())), Here(|| sheet().is_some()), Front),
    ("not all as read", shut, Here(|| sheet().is_none()), Nothing),
    ("the first window", crate::welcome::open, Here(crate::welcome::is_tidy), Front),
    ("an address with a password", || crate::welcome::again("ana@icloud.com", "iCloud"), Here(crate::welcome::is_open), Front),
    ("the password is refused", || crate::welcome::refused("ana@icloud.com", &Why::Refused("iCloud".into(), "Authentication failed".into())), Here(crate::welcome::is_open), Front),
    ("no servers are found", || crate::welcome::refused("ana@studionorte.example", &Why::Unknown), Here(crate::welcome::is_open), Front),
    ("the browser is done", crate::welcome::arrived, Here(crate::welcome::is_tidy), Front),
    ("a company has to approve", || crate::welcome::refused("", &Why::Company), Here(crate::welcome::is_tidy), Front),
    ("IMAP is off at Outlook", || crate::welcome::refused("ana@outlook.com", &Why::Closed("User is authenticated but not connected.".into())), Here(crate::welcome::is_tidy), Front),
    ("no mailbox at Microsoft", || crate::welcome::refused("ana@studionorte.example", &Why::Homeless("The mailbox is either inactive, soft-deleted, or is hosted on-premise.".into())), Here(crate::welcome::is_tidy), Front),
    ("a long no", || crate::welcome::refused("ana@studionorte.example", &Why::Refused("studionorte.example".into(), "Please log in via your web browser: https://support.studionorte.example/mail/accounts/answer/78754 (Failure). Your account may be locked after too many attempts.".into())), Here(crate::welcome::is_tidy), Front),
    ("an address is typed", || { crate::welcome::done(); crate::welcome::open(); crate::welcome::typed("ana@icloud.com"); }, Here(|| crate::welcome::is_tidy() && crate::welcome::can("Add Account")), Front),
    ("the servers of an address", || crate::welcome::press("Enter Server Settings"), Here(|| crate::welcome::is_tidy() && crate::welcome::server().as_deref() == Some("imap.mail.me.com")), Front),
    ("back to the address", || crate::welcome::press("Back"), Here(|| crate::welcome::server().is_none() && crate::welcome::can("Enter Server Settings")), Nothing),
    ("an address at Google", || crate::welcome::refused("ana@gmail.com", &Why::Google), Here(crate::welcome::is_tidy), Front),
    ("the servers by hand", || crate::welcome::press("Enter Server Settings"), Here(|| crate::welcome::is_tidy() && crate::welcome::server().as_deref() == Some("") && !crate::welcome::can("Add Account")), Front),
    ("another address at Microsoft", || crate::welcome::refused("ana@outlook.com", &Why::Microsoft), Here(crate::welcome::is_tidy), Front),
    ("notifications are offered", || crate::welcome::offer(true), Here(|| crate::welcome::is_tidy() && crate::welcome::offers()), Front),
    ("the look of paper", || { crate::welcome::done(); prefs::choose(|settings| settings.look = "paper".into()); click(2, Held::empty()); }, Here(|| is_open(2) && crate::draw::themed(|t| t.paper) && laid()), Main),
    ("the look from before", || prefs::choose(|settings| settings.look = "classic".into()), Here(|| is_open(2) && crate::draw::themed(|t| !t.paper) && !laid()), Main),
    ("the mail under the list", || { crate::welcome::done(); pane("bottom"); click(2, Held::empty()); }, Here(|| is_open(2) && stand(|list, mail, away| !away && list.size.width > 700.0 && mail.origin.y + mail.size.height <= list.origin.y + 2.0)), Main),
    ("a larger interface", || prefs::choose(|settings| settings.zoom = 130), Here(|| is_open(2) && fills(1.3) && sidebar() > 290.0), Main),
    ("a smaller interface", || { prefs::choose(|settings| (settings.zoom, settings.reading_pane) = (80, "right".into())); click(3, Held::empty()); }, Here(|| is_open(3) && fills(0.8) && stand(|list, mail, away| !away && mail.origin.x >= list.origin.x + list.size.width - 2.0)), Main),
    ("the mail over the list", || { prefs::choose(|settings| settings.zoom = 100); pane("off"); }, Here(|| is_open(3) && fills(1.0) && veiled() && stand(|list, mail, away| !away && (list.size.width - mail.size.width).abs() < 2.0)), Main),
    ("back to the list", || { with_window(|w| _ = w.window.makeFirstResponder(Some(&w.list))); key(53); }, Here(|| !veiled() && stand(|_, _, away| away)), Main),
    ("an arrow only marks", || key(125), Here(|| chosen() == 1 && stand(|_, _, away| away)), Nothing),
    ("return opens it", || key(36), Here(|| stand(|_, _, away| !away)), Main),
    ("each mail for itself", || { pane("right"); with_window(|w| ROWS.set(w.list.len())); prefs::choose(|settings| settings.conversations = false); }, Here(|| rows() > ROWS.get()), Main),
    ("conversations again", || prefs::choose(|settings| settings.conversations = true), Here(|| rows() == ROWS.get()), Nothing),
    ("narrow", || with_window(|w| { crate::welcome::done(); w.window.makeFirstResponder(Some(&w.list)); w.window.setContentSize(NSSize::new(960.0, 620.0)); }), Here(|| true), Main),
    // SAFETY: `toggleSidebar:` takes any sender or none.
    ("no sidebar", || _ = unsafe { app().sendAction_to_from(sel!(toggleSidebar:), None, None) }, Here(|| true), Main),
    // SAFETY: as above.
    ("the sidebar again", || { _ = unsafe { app().sendAction_to_from(sel!(toggleSidebar:), None, None) }; with_window(|w| w.window.setContentSize(NSSize::new(1440.0, 860.0))); }, Here(|| true), Nothing),
    ("words in a document", || with_window(|w| w.header.search("moored")), Late(|| says("In Berth contract.pdf: ")), Main),
    ("words on a scanned page", || with_window(|w| w.header.search("barometer")), Late(|| says("In Receipt 118.pdf: ")), Main),
    ("words on a photo", || with_window(|w| w.header.search("lighthouse")), Late(|| says("In Trips.png: ")), Main),
    ("the mail with the photo", || click(0, Held::empty()), Here(|| { let mut open = false; reader::with_front(|reader| open = reader.paper.title() == "Papers for the marina"); open }), Main),
    ("no search any more", || with_window(|w| w.header.search("")), Here(|| { let mut any = false; with_window(|w| any = w.list.len() > 10); any }), Nothing),
    ("new mail while the first row is in sight", || arrive(3.0, "A-moment-ago"), Late(|| arrived() == (true, 0.0, None)), Main),
    ("new mail over what is in sight", || arrive(700.0, "A-moment-ago"), Late(|| { let (is, down, says) = arrived(); is && down > 700.0 && says.as_deref() == Some("1 New Message") }), Main),
    ("its button goes there", || with_window(|w| w.list.press_fresh()), Here(|| { let (_, down, says) = arrived(); down == 0.0 && says.is_none() }), Main),
    ("a mail for the web view", || arrive(0.0, "Lanterns/web"), Late(|| has_dot(true)), Nothing),
    ("it is open and has no dot", || { let mut row = None; with_window(|w| row = w.list.holding("Lanterns")); row.into_iter().for_each(|row| click(row, Held::empty())); }, Here(|| has_dot(false)), Main),
    ("its answer comes behind another window", || { composer::open(Start::New); arrive(0.0, "Lanterns/again"); }, Late(|| lanterns() == Some((true, "(2)".into()))), Main),
    ("back at the window it has no dot", || press("Delete"), Here(|| !other() && has_dot(false)), Main),
    ("a mail to somebody new", || composer::open(Start::New), Here(other), Nothing),
    ("the first letter of a name", || strike("w"), Late(stays), Front),
    ("letters out of the middle of a name", || strike("hit"), Here(|| suggested() == ("whit".into(), true)), Front),
    ("Return takes the suggestion", || strike("\r"), Here(|| composer::recipients().contains("Hannah Whitlock <")), Front),
    ("a comma takes none", || strike("whit,"), Here(|| suggested().0.ends_with("whit, ") && composer::recipients().ends_with(">, whit")), Front),
    ("an address that is like a known one", || strike("hannah@new.example\r"), Here(|| composer::recipients().ends_with(">, whit, hannah@new.example")), Front),
    ("somebody with a suggestion", || strike("tomas"), Here(|| { let (says, list) = suggested(); list && says.ends_with("tomas") }), Nothing),
    ("a click takes it", || if let Some(list) = suggestions() {
        for kind in [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] {
            let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind, NSPoint::new(60.0, list.frame().size.height - 12.0), Held::empty(), 0.0, list.windowNumber(), None, 0, 1, 1.0,
            );
            event.inspect(|event| app().postEvent_atStart(event, false));
        }
    }, Here(|| !suggested().1 && composer::recipients().contains("Lindqvist <")), Front),
    ("nobody gets that mail", || press("Delete"), Here(|| !other()), Nothing),
    ("dark", || { theme("dark"); click(5, Held::empty()); }, Here(|| crate::draw::themed(|t| t.dark)), Main),
    ("a new version comes while it opens", || { theme("light"); crate::update::say_comes("0.2.0", 60.0); }, Here(|| crate::toast::window().is_some()), Main),
    ("the new version is here", || crate::update::say_here("0.2.0"), Here(|| crate::toast::window().is_some()), Main),
    ("a new version is ready", || { crate::offer("0.2.0"); crate::update::say_ready("0.2.0"); }, Here(|| crate::toast::window().is_some()), Main),
    ("a new version is ready in the dark", || { theme("dark"); crate::update::say_ready("0.2.0"); }, Here(|| crate::draw::themed(|t| t.dark)), Main),
    ("an account is to go", || { theme("light"); prefs::open(Tab::Accounts, last_account()); prefs::press_on_page("Remove Account"); }, Here(|| sheet().is_some()), Front),
    // SAFETY: as above.
    ("the account is gone, at Google too", || _ = front().and_then(|sheet| sheet.defaultButtonCell()).inspect(|button| unsafe { button.performClick(None) }), Gmail(|before, now| ended(now) == ended(before) + 1), Main),
    ("every button has air beside its words", || crate::button::tight().iter().for_each(|one| println!("tight: {one}")), Here(|| crate::button::tight().is_empty()), Nothing),
];

/// So many accounts have taken their permission back at Google.
fn ended(gmail: &Value) -> usize {
    gmail.as_array().into_iter().flatten().filter(|one| one["revoked"] == true).count()
}

fn last_account() -> Option<u16> {
    let mut last = None;
    crate::with_mails(|mails| last = mails.accounts.borrow().last().map(|own| own.id));
    last
}

/// Whether the first row says that a file has the words of the search.
fn says(words: &str) -> bool {
    let mut is = false;
    with_window(|w| is = w.list.beginnings().iter().any(|row| row.starts_with(words)));
    is
}

/// How many folders the sidebar shows under an account. `None` while a line of it is not drawn.
fn unfolded() -> Option<usize> {
    let mut folders = None;
    with_window(|w| folders = w.places.unfolded());
    folders
}

/// Puts the line beside the sidebar somewhere else, as a hand drags it.
fn drag(to: f64) {
    with_window(|w| {
        if let Some(panes) = w.window.contentViewController().and_then(|panes| panes.downcast::<NSSplitViewController>().ok()) {
            panes.splitView().setPosition_ofDividerAtIndex(to, 0);
        }
    });
}

/// Whether the sidebar is as wide as that, and drawn up to its right edge. The chosen row ends 10 points before it, and pictures are a little wider than what is in them.
fn is_drawn(wide: f64) -> bool {
    let mut is = false;
    with_window(|w| {
        let own = w.places.frame().size.width;
        is = (own - wide).abs() < 2.0 && (own - 10.5..own + 0.5).contains(&crate::tiles::reach(&w.places));
    });
    is
}

/// Presses the button for the older mail under an answer.
fn older(words: &str) {
    composer::original(words).inspect(|button| _ = button.accessibilityPerformPress());
}

/// What the button for unsent mail at the foot of the sidebar says.
fn foot() -> Option<String> {
    let mut words = None;
    with_window(|w| words = w.foot.words());
    words
}

/// Buttons that cover a part of each other, in the open mail and in every window.
fn crossed() -> Vec<String> {
    let mut all = vec![];
    reader::all().iter().for_each(|reader| all.extend(reader.paper.crossed()));
    for window in app().windows().to_vec().iter().filter(|window| window.isVisible()) {
        let mut buttons = vec![];
        window.contentView().inspect(|ground| gather(ground, &mut buttons));
        for (n, (one, name)) in buttons.iter().enumerate() {
            all.extend(buttons[n + 1..].iter().filter(|(other, _)| crate::paper::crosses(*one, *other)).map(|(_, other)| format!("{name} and {other}")));
        }
    }
    all
}

/// Every button that can be seen under this view, where it stands in the window, and what it says.
fn gather(view: &NSView, all: &mut Vec<(NSRect, String)>) {
    if view.isHidden() {
        return;
    }
    let area = view.alignmentRectForFrame(view.bounds());
    if let Some(button) = view.downcast_ref::<Button>() {
        return all.push((view.convertRect_toView(area, None), button.words().to_string()));
    }
    if let Some(button) = view.downcast_ref::<objc2_app_kit::NSButton>() {
        return all.push((view.convertRect_toView(area, None), button.title().to_string()));
    }
    view.subviews().to_vec().iter().for_each(|view| gather(view, all));
}

fn older_says(words: &str) -> bool {
    composer::original(words).is_some()
}

thread_local! {
    /// How long the list was when each row was a conversation.
    static ROWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn rows() -> usize {
    let mut rows = 0;
    with_window(|w| rows = w.list.len());
    rows
}

/// Whether the list is out of sight, because something lies over it.
fn veiled() -> bool {
    let mut is = false;
    with_window(|w| is = w.list.enclosingScrollView().is_some_and(|scroll| scroll.alphaValue() < 0.5));
    is
}

/// Whether the mail of this row is open, and has been since before the list was asked for again.
fn is_open(row: usize) -> bool {
    let mut is = false;
    with_window(|w| is = w.list.chosen() == Some(row) && w.reader.opened().is_some());
    is
}

/// The mail is a sheet of its own, with the ground of the window beside it and under it.
fn laid() -> bool {
    let mut is = false;
    with_window(|w| {
        let free = |view: &NSView, whole: &NSView| (whole.bounds().size.width - view.frame().size.width, view.frame().origin.y);
        let Some(ground) = crate::ground(&w.reader.scroll) else { return };
        // SAFETY: the pane stays for as long as the window.
        is = unsafe { ground.superview() }.is_some_and(|whole| { let (beside, under) = free(&ground, &whole); beside > 5.0 && under > 5.0 });
    });
    is
}

/// Whether the sidebar, the list and the mail reach the edges of their panes, with the interface shown so large.
fn fills(zoom: f64) -> bool {
    let mut is = false;
    with_window(|w| {
        let panes = [w.places.enclosingScrollView(), w.list.enclosingScrollView(), Some(w.reader.scroll.clone())];
        is = panes.into_iter().flatten().zip(["sidebar", "list", "mail"]).fold(true, |good, (scroll, name)| {
            let (clip, own) = (scroll.contentView(), scroll.documentView().map_or(0.0, |inside| inside.frame().size.width));
            let fits = (own * zoom - scroll.frame().size.width).abs() < 20.0;
            if !fits {
                eprintln!("the {name} is {own} wide in a pane of {} at {}, which shows {}", clip.frame().size.width, scroll.magnification(), clip.bounds().size.width);
            }
            good && fits
        });
    });
    is
}

/// How wide the sidebar is.
fn sidebar() -> f64 {
    let mut wide = 0.0;
    with_window(|w| wide = w.places.enclosingScrollView().map_or(0.0, |scroll| scroll.frame().size.width));
    wide
}

/// What a question over the window says and offers. macOS keeps such a sheet out of our pictures.
fn words(view: &NSView, all: &mut Vec<String>) {
    if let Some(button) = view.downcast_ref::<NSButton>() {
        all.push(format!("[{}]", button.title()));
    } else if let Some(text) = view.downcast_ref::<NSTextField>() {
        all.push(text.stringValue().to_string());
    }
    view.subviews().to_vec().iter().for_each(|inner| words(inner, all));
}

fn pane(name: &str) {
    prefs::choose(|settings| settings.reading_pane = name.into());
}

/// Whether the list and the mail are where they should be, counted from the lower left corner of the window, and whether the mail is out of sight.
fn stand(good: fn(NSRect, NSRect, bool) -> bool) -> bool {
    let mut is = false;
    with_window(|w| if let Some(list) = w.list.enclosingScrollView() {
        let mail = &w.reader.scroll;
        is = good(list.convertRect_toView(list.bounds(), None), mail.convertRect_toView(mail.bounds(), None), mail.isHidden());
    });
    is
}

/// Where the invented Gmail is.
fn gmail() -> Option<String> {
    let google: Value = std::fs::read(format!("{}/google.json", crate::option("--data")?)).ok().and_then(|file| serde_json::from_slice(&file).ok())?;
    Some(google["installed"]["api_uri"].as_str()?.to_string())
}

/// What the invented Gmail has now.
fn told(from: &str) -> Option<Value> {
    ask(from, "told")
}

/// A mail comes in while somebody looks at the list, which is so far down.
fn arrive(down: f64, what: &'static str) {
    with_window(|w| w.list.scroll_to(down));
    ROWS.set(rows());
    std::thread::spawn(move || gmail().and_then(|from| ask(&from, &format!("arrive/0/{what}"))));
}

/// Whether that mail is in the list, how far down the list is now, and what the button over it says.
fn arrived() -> (bool, f64, Option<String>) {
    let mut now = (false, 0.0, None);
    with_window(|w| now = (w.list.len() == ROWS.get() + 1, w.list.visibleRect().origin.y, w.list.fresh()));
    now
}

/// The row of the mail that only the web view can show: whether it has the dot of an unread mail, and how many mails are in it.
fn lanterns() -> Option<(bool, String)> {
    let mut dot = None;
    with_window(|w| dot = w.list.dot("Lanterns"));
    dot
}

fn has_dot(on: bool) -> bool {
    lanterns().is_some_and(|(dot, _)| dot == on)
}

/// Keys that a hand strikes in the window in front, one after the other, for what only answers to those.
fn strike(keys: &'static str) {
    std::thread::spawn(move || for letter in keys.chars() {
        there(move || {
            let (text, code) = (NSString::from_str(&letter.to_string()), if letter == '\r' { 36 } else { 0 });
            for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
                let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                    kind, NSPoint::new(0.0, 0.0), Held::empty(), 0.0, front().map_or(0, |window| window.windowNumber()), None, &text, &text, false, code,
                );
                event.inspect(|event| app().postEvent_atStart(event, false));
            }
        });
        std::thread::sleep(Duration::from_millis(130));
    });
}

/// AppKit's list of suggestions, when it is on the screen.
fn suggestions() -> Option<Retained<NSWindow>> {
    app().windows().to_vec().into_iter().find(|window| window.isVisible() && window.class().name() == c"NSTextViewCompletionWindow")
}

/// Whether that list is still there after a second.
fn stays() -> bool {
    thread_local!(static SEEN: Cell<Option<Instant>> = const { Cell::new(None) });
    SEEN.set(suggestions().and(SEEN.get().or_else(|| Some(Instant::now()))));
    SEEN.get().is_some_and(|seen| seen.elapsed() > Duration::from_secs(1))
}

/// What stands in the field that is typed in, and whether suggestions are under it.
fn suggested() -> (String, bool) {
    let field = front().and_then(|window| window.firstResponder()).and_then(|there| there.downcast::<objc2_app_kit::NSTextView>().ok());
    (field.map_or_else(String::new, |field| field.string().to_string()), suggestions().is_some())
}

fn ask(from: &str, what: &str) -> Option<Value> {
    let place = from.strip_prefix("http://")?.trim_end_matches('/');
    let mut line = std::net::TcpStream::connect(place).ok()?;
    line.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    write!(line, "GET /{what} HTTP/1.1\r\nHost: {place}\r\nConnection: close\r\n\r\n").ok()?;
    let (mut line, mut long, mut head) = (BufReader::new(line), 0, String::new());
    // It keeps the line open after the answer, so the length says where that ends.
    while line.read_line(&mut head).ok()? > 2 {
        long = head.strip_prefix("Content-Length: ").map_or(long, |n| n.trim().parse().unwrap_or(0));
        head.clear();
    }
    let mut body = vec![0; long];
    line.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

/// Does it on the main thread and waits for it.
pub fn there<T: Send + 'static>(act: impl FnOnce() -> T + Send + 'static) -> T {
    let (tell, hear) = mpsc::channel();
    DispatchQueue::main().exec_async(move || _ = tell.send(act()));
    hear.recv().expect("the main thread goes on")
}

fn picture(of: Of, path: String) {
    there(move || {
        let mut main = None;
        with_window(|w| main = Some(w.window.clone()));
        let window = match of {
            Main => main,
            Front => sheet().or_else(front).or(main),
            Both => sheet().and_then(|sheet| sheet.sheetParent()).or(main),
            Nothing => None,
        };
        if let Some(view) = window.as_ref().filter(|window| window.sheetParent().is_some()).and_then(|sheet| sheet.contentView()) {
            let mut all = vec![];
            words(&view, &mut all);
            println!("{}: {}", path.rsplit('/').next().unwrap_or_default(), all.join(" | "));
        }
        if let (Both, Some(window), Some(sheet)) = (of, &window, sheet()) {
            // Between the two lies one of the system that takes the light from what is under the sheet.
            let dims = app().windows().to_vec().into_iter().filter(|one| one.isVisible() && one.class().name().to_string_lossy().contains("Dim")).map(|one| one.windowNumber());
            measure::shoot_all(window, &[sheet.windowNumber()].into_iter().chain(dims).collect::<Vec<_>>(), &path);
            // A question of the system is not on that picture. It draws itself on one of its own, and this says where it belongs.
            let (under, over) = (window.frame(), sheet.frame());
            println!("sheet of {}: {} {} {} {}", path.rsplit('/').next().unwrap_or_default(), over.origin.x - under.origin.x, under.origin.y + under.size.height - over.origin.y - over.size.height, over.size.width, over.size.height);
            return measure::shoot(&sheet, &path.replace(".png", ".sheet.png"));
        }
        window.inspect(|window| measure::shoot(window, &path));
    });
}

fn menus(menu: &NSMenu) -> Vec<Value> {
    menu.itemArray().to_vec().iter().map(|item| match item.submenu() {
        Some(inner) => json!({ "name": inner.title().to_string(), "items": menus(&inner) }),
        None => json!(format!("{}{}{}", item.title(), if item.keyEquivalent().length() > 0 { " *" } else { "" }, if item.image().is_some() { " +" } else { "" })),
    }).collect()
}

pub fn start(folder: String) {
    let (Some(_), Some(_)) = (crate::option("--data"), crate::option("--keys")) else { return eprintln!("the tour needs --data and --keys of invented accounts") };
    let Some(at) = gmail() else { return eprintln!("the tour needs an invented Gmail") };
    std::thread::spawn(move || {
        let mut out = vec![];
        let save = |out: &Vec<Value>| _ = std::fs::write(format!("{folder}/tour.json"), format!("{:#}\n", json!(out)));
        // The first mails have to come in. Before that there is the shape of them.
        std::thread::sleep(Duration::from_millis(700));
        picture(Main, format!("{folder}/00-first-mail-comes.png"));
        std::thread::sleep(Duration::from_secs(6));
        there(|| {
            // SAFETY: the method takes a flag.
            let () = unsafe { msg_send![&app(), activateIgnoringOtherApps: true] };
        });
        let album = crate::option("--album").is_some();
        let mut before = Value::Null;
        for (n, (name, act, good, of)) in if album { album::steps() } else { STEPS.to_vec() }.into_iter().enumerate() {
            // Another app can come to the front in the middle of a tour. Then keys and new windows do not come here, and the notes say so.
            let behind = there(|| !app().isActive());
            if behind {
                there(|| {
                    // SAFETY: the method takes a flag.
                    let () = unsafe { msg_send![&app(), activateIgnoringOtherApps: true] };
                });
                std::thread::sleep(Duration::from_millis(400));
            }
            let ahead = std::mem::replace(&mut before, told(&at).unwrap_or_default());
            // If the program stops here, this says where.
            out.push(json!({ "step": name, "good": "stopped here" }));
            save(&out);
            let since = Instant::now();
            there(act);
            let mut fine = false;
            while !fine && since.elapsed() < Duration::from_secs(if matches!(good, Here(_)) { 4 } else { 60 }) {
                std::thread::sleep(Duration::from_millis(60));
                fine = match good {
                    Here(good) | Late(good) => there(good),
                    Gmail(good) => told(&at).is_some_and(|now| good(&before, &now)),
                    Since(good) => told(&at).is_some_and(|now| good(&ahead, &now)),
                };
            }
            // What the store knew then says why Gmail did not get it.
            if !fine && matches!(good, Gmail(_) | Since(_)) && let Some(data) = crate::option("--data") {
                for end in ["", "-wal"] {
                    _ = std::fs::read(format!("{data}/mail.db{end}")).and_then(|all| std::fs::write(format!("{folder}/{n:02}.db{end}"), all));
                }
            }
            let crossed = there(crossed);
            *out.last_mut().expect("just added") = json!({ "step": name, "good": fine && crossed.is_empty(), "crossed": crossed, "ms": since.elapsed().as_millis() as u64, "behind": behind });
            if !matches!(of, Nothing) {
                std::thread::sleep(Duration::from_millis(500));
                picture(of, format!("{folder}/{n:02}-{}.png", name.replace(' ', "-")));
            }
        }
        save(&out);
        if album {
            std::process::exit(0);
        }
        there(|| composer::open(Start::New));
        std::thread::sleep(Duration::from_millis(500));
        picture(Front, format!("{folder}/40-dark-writing.png"));
        there(shut);
        for (dark, pages) in [(true, &PAGES[4..5]), (false, &PAGES[..])] {
            there(move || theme(if dark { "dark" } else { "light" }));
            for (name, tab) in pages {
                let tab = *tab;
                there(move || prefs::open(tab, None));
                std::thread::sleep(Duration::from_millis(350));
                picture(Front, format!("{folder}/{}-settings-{name}.png", if dark { 41 } else { 42 }));
            }
        }
        there(|| {
            settings::change(|settings| settings.signatures.push(settings::Text {
                title: "Written by hand".into(), raw: true, subject: String::new(),
                html: "<table><tr><td style=\"border-left:3px solid #0a84ff;padding-left:12px\"><b>Ana Reyes</b><br>Studio Norte<br><a href=\"https://studio.example\">studio.example</a></td></tr></table>".into(),
            }));
            // Another page first, so that this one is built again.
            prefs::open(Tab::General, None);
            prefs::open(Tab::Signatures, None);
        });
        std::thread::sleep(Duration::from_millis(500));
        picture(Front, format!("{folder}/43-signature-as-html.png"));
        // `*`: has a key, `+`: has a symbol.
        out.push(there(|| {
            app().mainMenu().map_or(Value::Null, |menu| json!({ "menus": menus(&menu) }))
        }));
        save(&out);
        std::process::exit(0);
    });
}
