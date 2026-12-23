//! `--demo <folder>`: shows at the real Gmail what the program does with an account, for the video that Google wants to see before it approves the
//! app. `--only <address>` names the one account that it may use. It writes to that same address, and touches nothing but the conversation that
//! it began itself: every step looks at the subject first. The person only presses the buttons on Google's own pages.
use std::process::Command;
use std::time::{Duration, Instant};

use engine::index::{FLAGGED, INBOX, TRASH, UNREAD};
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, Message, msg_send, sel};
use objc2_app_kit::{NSBackingStoreType, NSColor, NSScreen, NSView, NSWindow, NSWindowStyleMask};
use serde_json::{Value, json};

use crate::deed::{self, Deed};
use crate::draw::rect;
use crate::tour::{click, front, mails, press, sheet, there, typed};
use crate::{composer, with_mails, with_window};

/// The label that the demo makes, and takes away again at its end.
const LABEL: &str = "Mailwoot demo";

pub fn on() -> bool {
    crate::option("--demo").is_some()
}

/// Opens a page in the clean browser of the demo, where only one account is signed in. `None` when this is no demo.
pub fn browser(page: &str) -> Option<bool> {
    let profile = crate::option("--browser").filter(|_| on())?;
    Some(Command::new("/usr/bin/open").args(["-na", "Google Chrome", "--args", &format!("--user-data-dir={profile}"), page]).status().is_ok_and(|end| end.success()))
}

/// Brings the program to the front, also when macOS does not want to take the place of the browser.
fn forward() {
    if let Some(app) = std::env::current_exe().ok().as_deref().and_then(|path| path.ancestors().nth(3)) {
        let _ = Command::new("/usr/bin/open").arg(app).status();
    }
    there(crate::bring);
    wait(5, || there(|| front().is_some()));
}

fn wait(seconds: u64, mut until: impl FnMut() -> bool) -> bool {
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(seconds) {
        if until() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    false
}

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn is_ours(mail: u32, subject: &str) -> bool {
    let mut ours = false;
    with_mails(|mails| ours = mails.about(mail).is_some_and(|about| about.3.subject.contains(subject)));
    ours
}

/// Does it with the open conversation, if that is the one of the demo.
fn with_ours(subject: &'static str, act: impl FnOnce(&[u32]) + Send + 'static) -> bool {
    there(move || {
        let mails = mails();
        let ours = !mails.is_empty() && mails.iter().all(|mail| is_ours(*mail, subject));
        if ours {
            act(&mails);
        }
        ours
    })
}

/// What the conversation of the demo has now, and of how many mails it is made.
fn state(subject: &'static str) -> (u16, usize) {
    there(move || {
        let mut state = (0, 0);
        with_window(|w| {
            let Some(mail) = (0..w.list.len().min(20)).filter_map(|n| w.list.mail(n)).find(|mail| is_ours(*mail, subject)) else { return };
            with_mails(|mails| state = (mails.flags(&[mail]).0, mails.conversation(mail).map_or(0, |(_, all)| all.len())));
        });
        state
    })
}

/// Looks for the conversation of the demo and says on which line it is.
fn find(subject: &'static str) -> Option<usize> {
    there(move || with_window(|w| if w.header.typed() != subject { w.header.search(subject) }));
    let mut line = None;
    wait(3, || {
        line = there(move || {
            let mut line = None;
            with_window(|w| line = (0..w.list.len().min(20)).find(|n| w.list.mail(*n).is_some_and(|mail| is_ours(mail, subject))));
            line
        });
        line.is_some()
    });
    line
}

fn write(text: &str) {
    for letter in text.chars() {
        there(move || typed(&letter.to_string()));
        pause(28);
    }
}

/// Where a view is in its window, counted from the top left.
fn place(view: &NSView, window: &NSWindow) -> Value {
    let at = view.convertRect_toView(view.visibleRect(), None);
    json!([at.origin.x, window.frame().size.height - at.origin.y - at.size.height, at.size.width, at.size.height])
}

/// The window at its place for the video, and a plain ground behind it, so that nothing else on the Mac is seen.
fn stage() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(screen) = NSScreen::screens(mtm).firstObject().map(|screen| screen.frame()) else { return };
    // SAFETY: the usual way to make a window. It stays until the program ends, so AppKit may not release it.
    let ground: Retained<NSWindow> = unsafe {
        let ground = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), screen, NSWindowStyleMask::Borderless, NSBackingStoreType::Buffered, false);
        ground.setReleasedWhenClosed(false);
        ground
    };
    ground.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(0.90, 0.93, 0.97, 1.0)));
    ground.orderFront(None);
    std::mem::forget(ground.retain());
    let area: Vec<f64> = crate::option("--area").unwrap_or_default().split(',').filter_map(|n| n.parse().ok()).collect();
    with_window(|w| {
        if let [x, y, wide, high] = area[..] {
            w.window.setFrame_display(rect(x, screen.size.height - y - high, wide, high), true);
        }
        w.window.makeKeyAndOrderFront(None);
    });
}

pub fn start(folder: String) {
    let (Some(only), Some(_), Some(_)) = (crate::option("--only"), crate::option("--keys"), crate::option("--data")) else {
        return eprintln!("the demo needs --only, --keys and --data");
    };
    std::thread::spawn(move || {
        let mut out: Vec<Value> = vec![];
        let mut told = |name: &str, fine: bool| {
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
            let over = there(|| sheet().map(|sheet| { let at = sheet.frame(); json!([at.origin.x, at.origin.y, at.size.width, at.size.height]) }));
            out.push(json!({ "step": name, "good": fine, "at": at, "sheet": over }));
            _ = std::fs::write(format!("{folder}/demo.json"), format!("{:#}\n", json!(out)));
            fine
        };
        let subject: &'static str = format!("Weekend hike {}", 1000 + std::process::id() % 9000).leak();
        let account = |address: &str| {
            let address = address.to_string();
            there(move || {
                let mut own = (None, 0);
                with_mails(|mails| own = (mails.accounts.borrow().iter().find(|own| own.address.eq_ignore_ascii_case(&address)).map(|own| own.id), mails.accounts.borrow().len()));
                own
            })
        };

        pause(1500);
        there(stage);
        forward();
        told("start", true);
        pause(2500);
        there(|| with_window(crate::Window::sign_in));
        told("sign in", true);
        let came = wait(400, || account(&only).1 > 0);
        let Some(own) = account(&only).0 else {
            told(if came { "another account signed in, so nothing was done" } else { "nobody signed in" }, false);
            std::process::exit(1);
        };
        pause(1200);
        forward();
        told("signed in", true);
        let panes = there(|| {
            let mut panes = Value::Null;
            with_window(|w| {
                let at = w.window.frame();
                panes = json!({ "window": [at.origin.x, at.origin.y, at.size.width, at.size.height], "places": place(&w.places, &w.window), "list": place(&w.list, &w.window), "reader": place(&w.reader.scroll, &w.window) });
            });
            panes
        });
        _ = std::fs::write(format!("{folder}/panes.json"), panes.to_string());
        told("the inbox", wait(25, || there(|| { let mut any = false; with_window(|w| any = w.list.len() > 0); any })));
        pause(3000);

        let to = format!("mailto:{only}?subject={}", subject.replace(' ', "%20"));
        there(move || { composer::write_to(&to); composer::into_text(); });
        told("compose", true);
        pause(900);
        write("Hi! Shall we walk to the lake on Saturday? I can bring lunch for everyone.");
        pause(1200);
        there(|| press("Send"));
        told("sent", wait(3, || there(|| !composer::busy_window())));
        pause(2500);

        there(|| with_window(|w| w.header.focus()));
        told("search", true);
        let there_now = wait(90, || {
            let found = find(subject).is_some() && state(subject).0 & INBOX != 0;
            if !found {
                there(|| with_window(|w| w.header.search("")));
                pause(1500);
            }
            found
        });
        if !told("found", there_now) {
            std::process::exit(1);
        }
        pause(1500);
        let line = find(subject).unwrap_or_default();
        there(move || with_window(|w| if w.list.mail(line).is_some_and(|mail| is_ours(mail, subject)) { click(line, objc2_app_kit::NSEventModifierFlags::empty()) }));
        told("read", wait(5, || state(subject).0 & UNREAD == 0));
        pause(3000);

        told("reply", with_ours(subject, |mails| deed::run(Deed::Reply, mails)));
        pause(1200);
        write("Good idea. I will bring the map and some water.");
        pause(1200);
        there(|| press("Send"));
        told("reply sent", wait(40, || state(subject).1 > 1));
        pause(2500);

        let again = || {
            // A new mail in it may have moved the line, or the conversation is no longer open.
            if !with_ours(subject, |_| ()) && let Some(line) = find(subject) {
                there(move || with_window(|w| w.list.choose(line)));
                pause(500);
            }
        };
        again();
        let done = with_ours(subject, |mails| deed::run(Deed::Flag, mails));
        told("star", done && wait(5, || state(subject).0 & FLAGGED != 0));
        pause(2000);
        again();
        // Opening it has marked it as read, so this makes it unread.
        let done = with_ours(subject, |mails| deed::run(Deed::Read, mails));
        told("unread", done && wait(5, || state(subject).0 & UNREAD != 0));
        pause(2000);

        let label = move || there(move || {
            let mut label = None;
            with_mails(|mails| label = mails.labels(own).into_iter().find(|label| label.2 == LABEL).map(|label| label.1));
            label
        });
        let had = label().is_some();
        again();
        let done = with_ours(subject, |mails| deed::run(Deed::Labels, mails));
        pause(250);
        write(LABEL);
        told("label", done);
        pause(1500);
        there(|| if let (Some(_), Some(field)) = (sheet(), front().and_then(|window| window.firstResponder())) {
            // SAFETY: every responder has this method, which takes the name of a command. This is what the Return key does.
            let () = unsafe { msg_send![&field, doCommandBySelector: sel!(insertNewline:)] };
        });
        told("label made", wait(12, || label().is_some()));
        pause(2500);

        again();
        let done = with_ours(subject, |mails| deed::run(Deed::Archive, mails));
        told("archive", done && wait(6, || state(subject).0 & INBOX == 0));
        pause(3000);
        again();
        let done = with_ours(subject, |mails| deed::run(Deed::Trash, mails));
        told("trash", done && wait(6, || { let now = state(subject); now.1 == 0 || now.0 & TRASH != 0 }));
        pause(6000);

        let page = format!("https://mail.google.com/mail/u/0/?hl=en#search/in%3Aanywhere+{}", subject.replace(' ', "+"));
        told("the same at Gmail", browser(&page) == Some(true));
        pause(14_000);
        told("end", true);
        if let Some(gmail) = label().filter(|_| !had) {
            there(move || with_mails(|mails| mails.tell(Event::Label(own, Some(gmail), None))));
            told("the label is gone again", wait(8, || label().is_none()));
        }
        pause(1500);
        std::process::exit(0);
    });
}
