//! The program without a window. What macOS sets up to show a window takes many times the memory of the mail, and a program never gets it
//! back while it runs. So some time after the window was closed the program starts itself again without one: it keeps the mail in step,
//! tells about new mail, and makes the window when the person wants it back.
use std::cell::Cell;
use std::ffi::{CString, c_char, c_int};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::ptr::null;
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSWindowStyleMask};

use crate::{measure, option, with_mails, with_window};

/// So long after the last window was closed. Whoever comes back sooner finds everything as it was.
const PATIENCE: Duration = Duration::from_secs(120);
/// Google's page is given up after this.
pub const SIGNING_IN: Duration = Duration::from_secs(900);

unsafe extern "C" {
    static environ: *const *mut c_char;
    fn posix_spawn_file_actions_addinherit_np(actions: *mut libc::posix_spawn_file_actions_t, file: c_int) -> c_int;
}

thread_local! {
    static TURN: Cell<u32> = const { Cell::new(0) };
}

/// Whether this program was started without a window.
pub fn on() -> bool {
    std::env::args().any(|a| a == "--quiet")
}

/// Up to version 0.1.10 the program started itself again under its old number, also to put this version in its place, and then macOS refuses the icon
/// in the menu bar. Such a process is much older than the program in it, and makes room for a new one.
pub fn leave_old_number() {
    // SAFETY: the call fills in at most as many bytes as there are, and says how many.
    let started = unsafe {
        let mut about: libc::proc_bsdinfo = std::mem::zeroed();
        let size = size_of_val(&about) as c_int;
        (libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDTBSDINFO, 0, (&raw mut about).cast(), size) == size).then_some(about.pbi_start_tvsec)
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs());
    if on() && started.is_some_and(|started| started + 5 < now) {
        measure::log("leaves its old number");
        open_and_end(true);
    }
}

/// Something changed about the windows, or about which app is in front.
pub fn look() {
    let turn = TURN.get() + 1;
    TURN.set(turn);
    if !alone() {
        return;
    }
    // Trials do not wait two minutes.
    let patience = option("--leave").and_then(|seconds| seconds.parse().ok()).map_or(PATIENCE, Duration::from_secs);
    let _ = DispatchQueue::main().after(DispatchTime::try_from(patience).unwrap_or(DispatchTime::NOW), move || {
        if TURN.get() != turn || !alone() {
            return;
        }
        let mut busy = false;
        with_mails(|mails| busy = mails.signing_in.get().is_some_and(|since| since.elapsed() < SIGNING_IN));
        if busy {
            return look();
        }
        // Nobody looks, so this is also the moment for a new version.
        crate::update::install();
        start_over(true);
    });
}

/// There was a window, now there is none, and the person works in another app. The icon in the menu bar is a window for macOS too, one without a
/// title that is always in sight.
fn alone() -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let app = NSApplication::sharedApplication(mtm);
    let mut had = false;
    with_window(|_| had = true);
    had && !crate::composer::busy() && !crate::drafts::is_coming() && !app.isActive() && !app.isHidden() && app.windows().to_vec().iter()
        .filter(|window| window.styleMask().contains(NSWindowStyleMask::Titled)).all(|window| !window.isVisible() && !window.isMiniaturized())
}

/// What the next program is told: what a trial was told, and with a window also where the person was.
fn words(quiet: bool) -> Vec<String> {
    let mut words: Vec<String> = quiet.then(|| "--quiet".into()).into_iter().collect();
    for name in ["--data", "--keys", "--log", "--leave", "--updates"] {
        words.extend(option(name).into_iter().flat_map(|value| [name.to_string(), value]));
    }
    if !quiet {
        words.extend(crate::update::along());
    }
    words
}

/// Opens the app the way the Finder does it, once this program is gone, so that its window comes to the front. Says whether it could.
pub fn open_again() -> bool {
    measure::log("starts again");
    open_after(false)
}

/// What waits for the end of this program: nothing comes through this pipe, and it closes when the program is gone. macOS hears of that a moment
/// later. Without macOS better the program itself than no mail.
const AFTER: &str = r#"program=$1; shift; read -r _; sleep 0.1
/usr/bin/open "$@" && exit; while [ "$1" != --args ]; do shift; done; shift; exec "$program" "$@""#;

/// Has macOS start the app as soon as this program is gone. With both there at the same time the Dock gives the new one an icon of its own, and the
/// icon that the person keeps there loses its number. Without a window it stays behind the app that the person works in.
fn open_after(quiet: bool) -> bool {
    let (Some(app), Ok(program)) = (crate::update::bundle(), std::env::current_exe()) else { return false };
    let mut open = Command::new("/bin/sh");
    open.args(["-c", AFTER, "sh"]).arg(program).arg("-n").args(quiet.then_some("-g")).arg(app).arg("--args").args(words(quiet));
    let Ok(waits) = open.stdin(Stdio::piped()).process_group(0).spawn() else { return false };
    // Our end of the pipe stays open for as long as this program runs.
    std::mem::forget(waits);
    true
}

/// Comes back only when nothing could be started.
fn open_and_end(quiet: bool) {
    if open_after(quiet) {
        // SAFETY: nothing of this program is needed any more, and the new one starts when it is gone.
        unsafe { libc::_exit(0) };
    }
}

/// Puts a fresh copy of the program in the place of this one, with or without a window. The mail is safe at any moment, so nothing has to be
/// finished first. It is a new process, because the menu bar of macOS remembers a process by its number: one that starts again under the same
/// number counts as one that is about to end, and its icon is refused for as long as it runs.
pub fn start_over(quiet: bool) {
    measure::log(if quiet { "starts again without a window" } else { "starts again" });
    open_and_end(quiet);
    // Outside of a bundle, or when macOS would not: better without the icon than without the mail.
    let Ok(path) = std::env::current_exe().map(|path| path.into_os_string().into_vec()) else { return };
    let words: Vec<_> = std::iter::once(path).chain(words(quiet).into_iter().map(String::into_bytes)).filter_map(|word| CString::new(word).ok()).collect();
    let mut list: Vec<_> = words.iter().map(|word| word.as_ptr().cast_mut()).collect();
    list.push(null::<c_char>().cast_mut());
    // SAFETY: as Apple's documentation shows it. Every text lives until the call, which only comes back when it failed. All files but the usual
    // three are closed on the way, so the new program finds the mail free.
    let trouble = unsafe {
        let (mut how, mut files) = (std::mem::zeroed(), std::mem::zeroed());
        libc::posix_spawnattr_init(&raw mut how);
        libc::posix_spawnattr_setflags(&raw mut how, (libc::POSIX_SPAWN_SETEXEC | libc::POSIX_SPAWN_CLOEXEC_DEFAULT) as i16);
        libc::posix_spawn_file_actions_init(&raw mut files);
        for file in 0..3 {
            posix_spawn_file_actions_addinherit_np(&raw mut files, file);
        }
        libc::posix_spawn(std::ptr::null_mut(), words[0].as_ptr(), &raw const files, &raw const how, list.as_ptr(), environ)
    };
    measure::log(&format!("could not start again: {trouble}"));
}
