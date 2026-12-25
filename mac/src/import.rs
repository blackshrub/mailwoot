//! Mail from other programs, from the menu File: which files, what will happen with them, and how it went.
use std::cell::Cell;
use std::path::PathBuf;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use engine::bring::{self, Brought, Looked};
use engine::compose;
use engine::place::Folder;
use engine::worker::Event;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSModalResponse, NSModalResponseOK, NSOpenPanel, NSPopUpButton};
use objc2_foundation::NSString;

use crate::draw::rect;
use crate::mails::Place;
use crate::{grouped, toast, with_front_window, with_mails, with_window};

thread_local! {
    /// Where the last ones went.
    static INTO: Cell<Option<u16>> = const { Cell::new(None) };
}

/// Asks for the files.
pub fn open() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let mut any = false;
    with_mails(|mails| any = !mails.accounts.borrow().is_empty());
    if !any {
        return crate::say("Sign in first", "Imported mail goes into one of your accounts, so Mailwoot needs an account before it can import.", None);
    }
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setAllowsMultipleSelection(true);
    panel.setCanChooseDirectories(true);
    panel.setPrompt(Some(&NSString::from_str("Continue")));
    panel.setMessage(Some(&NSString::from_str("Choose mail files or a folder with them, from Apple Mail, Thunderbird, Google Takeout or another app. In Apple Mail, Mailbox > Export Mailbox makes one.")));
    let chosen = panel.clone();
    let done = RcBlock::new(move |button: NSModalResponse| if button == NSModalResponseOK {
        look(chosen.URLs().to_vec().iter().filter_map(|url| Some(url.path()?.to_string().into())).collect());
    });
    with_front_window(|window| panel.beginSheetModalForWindow_completionHandler(window, &done));
}

/// Reads them beside everything else, because there can be many gigabytes.
pub fn look(paths: Vec<PathBuf>) {
    toast::wait("Looking for mail\u{2026}", 600.0);
    std::thread::spawn(move || {
        engine::haste(engine::Haste::Soon);
        let looked = bring::look(&paths, &mut |_| true);
        DispatchQueue::main().exec_async(move || {
            toast::hide();
            ask(looked);
        });
    });
}

fn ask(looked: Looked) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if looked.mails.is_empty() {
        return if !looked.closed.is_empty() {
            crate::say("These files could not be read", "macOS keeps some folders closed to other apps, such as the one of Apple Mail. In Apple Mail, choose Mailbox > Export Mailbox, and then pick the exported folder here.", None)
        } else if looked.torn > 0 {
            crate::say("These messages are not complete", TORN, None)
        } else {
            crate::say("No mail found", "Mailwoot reads mbox, eml and emlx files, as Apple Mail, Thunderbird and Google Takeout write them. It cannot read the pst and olm files of Outlook.", None)
        };
    }
    let count = looked.mails.len();
    let (mut accounts, mut open) = (vec![], None);
    with_mails(|mails| accounts.clone_from(&mails.accounts.borrow()));
    with_window(|w| open = w.place().account);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&format!("Import {}?", many(count as u64))));
    let mut text = format!(
        "Mailwoot adds {} to your account under the label \u{201c}{}\u{201d}, marked as read and outside the Inbox. Mail that is there already is skipped.\n\nThis takes {} and uses up to {} of your storage at your mail service. You can go on working.",
        if count == 1 { "it" } else { "them" }, bring::LABEL, how_long(count), compose::size(looked.bytes as usize),
    );
    if looked.torn > 0 {
        text += &format!("\n\n{} left out. {TORN}", if looked.torn == 1 { "1 message is".into() } else { format!("{} messages are", grouped(looked.torn as u64)) });
    }
    if let Some(closed) = looked.closed.first() {
        let name = closed.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        text += &format!("\n\n{} could not be read.", match looked.closed.len() { 1 => format!("\u{201c}{name}\u{201d}"), n => format!("\u{201c}{name}\u{201d} and {} more", n - 1) });
    }
    alert.setInformativeText(&NSString::from_str(&text));
    alert.addButtonWithTitle(&NSString::from_str("Import"));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    let menu = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), rect(0.0, 0.0, 260.0, 26.0), false);
    if accounts.len() > 1 {
        accounts.iter().for_each(|own| menu.addItemWithTitle(&NSString::from_str(&own.address)));
        menu.selectItemAtIndex(accounts.iter().position(|own| Some(own.id) == open).unwrap_or(0) as isize);
        alert.setAccessoryView(Some(&menu));
    }
    let mails = Cell::new(looked.mails);
    let chosen = RcBlock::new(move |button: NSModalResponse| {
        let into = accounts.get(menu.indexOfSelectedItem().max(0) as usize).map(|own| own.id);
        if let Some(account) = into.filter(|_| button == NSAlertFirstButtonReturn) {
            INTO.set(Some(account));
            with_mails(|all| all.tell(Event::Bring(account, mails.take())));
        }
    });
    with_front_window(|window| alert.beginSheetModalForWindow_completionHandler(window, Some(&chosen)));
}

const TORN: &str = "Apple Mail keeps their attachments elsewhere. Choose Mailbox > Export Mailbox there, and then pick the exported folder here.";

fn many(count: u64) -> String {
    if count == 1 { "1 message".into() } else { format!("{} messages", grouped(count)) }
}

/// Gmail lets an account have about sixty in a minute: a look whether it is there, the way up, and the way back to this Mac.
fn how_long(mails: usize) -> String {
    match mails.div_ceil(60) {
        1 => "about a minute".into(),
        minutes @ ..100 => format!("about {minutes} minutes"),
        minutes => format!("about {} hours", (minutes + 30) / 60),
    }
}

/// All of it is done, or as much as the person wanted.
pub fn ended(brought: &Brought) {
    let there = match brought.there {
        0 => String::new(),
        1 => ". One was there already".into(),
        n => format!(". {} were there already", grouped(n)),
    };
    let text = format!("Imported {}{there}", many(brought.came));
    if brought.failed > 0 {
        let failed = if brought.failed == 1 { "1 message".into() } else { format!("{} messages", grouped(brought.failed)) };
        return crate::say(&format!("{failed} could not be imported"), &format!("{text}. Either your mail service did not take the rest, or the files have changed since. You can import them again, and nothing comes twice."), None);
    }
    if brought.all > 0 {
        toast::show(&text, (brought.came > 0).then(|| ("Show", Box::new(show) as Box<dyn Fn()>)), 10.0);
    }
}

/// Everything that ever came in like this.
fn show() {
    let mut place = None;
    with_mails(|mails| place = INTO.get().into_iter().chain(mails.accounts.borrow().iter().map(|own| own.id))
        .find_map(|account| Some(Place { account: Some(account), folder: Folder::Label(mails.labels(account).into_iter().find(|label| label.2 == bring::LABEL)?.0) })));
    if let Some(place) = place {
        with_window(|w| w.places.choose(place));
    }
}
