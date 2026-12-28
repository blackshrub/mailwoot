//! Where the app lies and what it finds there: a download moves to the Applications folder, two copies never work on the same mail, and mail that
//! can no longer be read is fetched again.
use std::fs::File;
use std::os::fd::{AsRawFd, IntoRawFd};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::{NSString, NSUserDefaults};

use crate::update;

/// Asks before there is a window to hang the question on. Gives the number of the button.
fn ask(mtm: MainThreadMarker, title: &str, text: &str, buttons: &[&str]) -> usize {
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    app.activate();
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(text));
    buttons.iter().for_each(|name| _ = alert.addButtonWithTitle(&NSString::from_str(name)));
    (alert.runModal() - NSAlertFirstButtonReturn).max(0) as usize
}

/// A download that was opened where it landed offers to move to where apps live. It goes on from there, and this copy ends.
pub fn move_in(mtm: MainThreadMarker) {
    let Some(app) = update::bundle() else { return };
    let (stays, home) = (NSString::from_str("staysWhereItIs"), PathBuf::from(std::env::var_os("HOME").unwrap_or_default()));
    let landed = ["Downloads", "Desktop"].iter().any(|folder| app.parent() == Some(&home.join(folder)));
    let own = NSUserDefaults::standardUserDefaults();
    if !(update::is_elsewhere(&app) || landed) || own.boolForKey(&stays) || !update::is_signed() {
        return;
    }
    let text = "From there you find it like any other app, and it can keep itself up to date.";
    if ask(mtm, "Move Mailwoot to the Applications folder?", text, &["Move to Applications", "Not Now"]) != 0 {
        // From a disk image it asks again, because the image is gone sooner or later.
        if landed {
            own.setBool_forKey(true, &stays);
        }
        return;
    }
    for folder in [PathBuf::from("/Applications"), home.join("Applications")] {
        let (new, there) = (folder.join(".Mailwoot.new.app"), folder.join("Mailwoot.app"));
        let _ = std::fs::remove_dir_all(&new);
        // Without the mark of a download: the person has allowed this very app to open a moment ago.
        let copied = std::fs::create_dir_all(&folder).is_ok() && Command::new("/usr/bin/ditto").arg("--noqtn").args([&app, &new]).status().is_ok_and(|how| how.success());
        let placed = copied && if there.exists() { update::swap(&new, &there) } else { std::fs::rename(&new, &there).is_ok() };
        // After a change of places this is the old app.
        let _ = std::fs::remove_dir_all(&new);
        if placed && Command::new("/usr/bin/open").arg("-n").arg(&there).status().is_ok_and(|how| how.success()) {
            std::process::exit(0);
        }
    }
    ask(mtm, "Mailwoot could not be moved", "Drag it into the Applications folder yourself. Until then it runs from where it is.", &["OK"]);
}

/// Keeps the folder with the mail for this program until it ends. If another copy has it, that one comes to the front and this one ends.
pub fn hold(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let Ok(file) = File::create(dir.join("lock")) else { return };
    // One that is just ending gets a moment.
    for _ in 0..30 {
        // SAFETY: the file is open.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            // It stays open, and with that locked, as long as the program runs.
            let _ = file.into_raw_fd();
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // A trial has the same name for macOS, and the app of the person is not to come up for it.
    if crate::option("--data").is_none() {
        let _ = Command::new("/usr/bin/open").args(["-b", crate::ID]).status();
    }
    std::process::exit(0);
}

/// The name of a file that says what the next start takes away before it opens the mail: `mail`, or `all`.
const CLEAN: &str = "clean";

/// The next start takes the mail off this Mac, and with `all` the accounts and settings too. It then names the addresses that Google still lets in.
pub fn clean_next(dir: &Path, all: bool, still_open: &[String]) -> bool {
    std::fs::write(dir.join(CLEAN), [if all { "all" } else { "mail" }].into_iter().chain(still_open.iter().map(|address| &**address)).collect::<Vec<_>>().join("\n")).is_ok()
}

/// Does what was wanted before this start. It goes on after a start that was cut short, because the word about it goes last.
pub fn clean(mtm: MainThreadMarker, dir: &Path) {
    let Ok(what) = std::fs::read_to_string(dir.join(CLEAN)) else { return };
    let mut what = what.lines();
    let (what, still_open) = (what.next().unwrap_or_default(), what.map(str::to_string).collect::<Vec<_>>());
    let drop = |name: &std::ffi::OsStr| {
        let path = dir.join(name);
        if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) }.is_ok() || !path.exists()
    };
    let mut good = true;
    if what == "all" {
        good = crate::net::forget();
        for one in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|one| one.file_name() != "lock" && one.file_name() != CLEAN) {
            good &= drop(&one.file_name());
        }
    } else {
        for name in MAIL {
            good &= drop(name.as_ref());
        }
    }
    drop(CLEAN.as_ref());
    if !good {
        ask(mtm, "Some of it could not be removed", "macOS did not let Mailwoot remove everything. Restart this Mac, open Settings and try again.", &["OK"]);
    }
    if !still_open.is_empty() {
        ask(mtm, "Google still lets Mailwoot in", &engine::worker::still_open(&still_open), &["OK"]);
    }
}

/// Everything that is a copy of the mail.
const MAIL: [&str; 5] = ["mail.db", "mail.db-wal", "mail.db-shm", "words", crate::mails::FIRST];

/// So many bytes the copy of the mail takes.
pub fn room(dir: &Path) -> usize {
    let of = |path: PathBuf| std::fs::metadata(path).map_or(0, |file| file.len() as usize);
    let words = std::fs::read_dir(dir.join("words")).into_iter().flatten().flatten().map(|one| of(one.path())).sum::<usize>();
    MAIL.iter().filter(|name| **name != "words").map(|name| of(dir.join(name))).sum::<usize>() + words
}

/// Something went wrong that is no fault of the files, so a new start helps.
pub fn stumbled(mtm: MainThreadMarker) {
    if ask(mtm, "Mailwoot has to start again", "It could not go on reading your mail. Nothing is lost.", &["Start Again", "Quit"]) != 0 {
        std::process::exit(0);
    }
}

/// The mail on this Mac cannot be read. All of it is at Gmail, so the person may have it fetched again. What was there is set aside and not deleted.
pub fn mend(mtm: MainThreadMarker, dir: &Path, newer: bool) {
    if newer {
        let text = "Your mail was last opened by a newer version of Mailwoot. Get the newest version at mailwoot.com, and everything is there again.";
        if ask(mtm, "This Mailwoot is too old for your mail", text, &["Open mailwoot.com", "Quit"]) == 0 {
            let _ = Command::new("/usr/bin/open").arg("https://mailwoot.com").status();
        }
        std::process::exit(0);
    }
    let text = "The copy of your mail on this Mac is damaged. Your mail service still has your mail, and Mailwoot can fetch it again. The damaged copy is set aside, \
                because a mail that you wrote in the last moments may only be in there.";
    if ask(mtm, "Mailwoot cannot read the mail on this Mac", text, &["Fetch Mail Again", "Quit"]) != 0 {
        std::process::exit(0);
    }
    let aside = dir.join(format!("damaged-{}", engine::when::now()));
    let moved = std::fs::create_dir_all(&aside).is_ok()
        && MAIL.iter().all(|name| !dir.join(name).exists() || std::fs::rename(dir.join(name), aside.join(name)).is_ok());
    if !moved {
        ask(mtm, "The mail could not be set aside", "macOS did not let Mailwoot change its folder. Restart this Mac and try again.", &["Quit"]);
        std::process::exit(0);
    }
}
