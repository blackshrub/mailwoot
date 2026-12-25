//! Keeps the app up to date by itself: it asks the website for the newest version and fetches it. When the window has only just opened, the new
//! version takes over at once and shows the window again. Later on a toast offers that, and after it a button at the foot of the sidebar. Whoever
//! presses neither gets the new version while nobody looks, which is when the app starts itself again without a window, or when it ends. macOS checks that the new app carries the same
//! signature as this one, so what the website says needs no trust.
use std::cell::{Cell, RefCell};
use std::ffi::{CString, c_char, c_int, c_uint};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null_mut;
use std::sync::mpsc::channel;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchTime};
use engine::sync::{Method, Reply};
use engine::update::{is_it, is_newer, offer};
use engine::when::now;
use engine::worker::Request;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, class, msg_send};
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSBundle, NSProcessInfo, NSString, NSURL, ns_string};

use crate::{is_at_rest, net, option, quiet, settings, toast, with_mails, with_window};

const ADDRESS: &str = "https://mailwoot.com/update.json";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Without a window, when everything that matters is done.
const FIRST: Duration = Duration::from_secs(5);
/// With one, as soon as its first picture is on the screen, so that the start has nothing to wait for.
const SOON: Duration = Duration::from_millis(300);
const AGAIN: Duration = Duration::from_secs(3600);
/// So many seconds an answer of the website holds. Whoever comes back to Mailwoot after that has it asked again.
const FRESH: u32 = 600;
/// The same for whoever opens the window.
const FRESH_WINDOW: u32 = 30;
/// So long after the window opened a new version still takes over by itself.
const OPENING: Duration = Duration::from_secs(30);
/// What the button for it says, wherever it stands.
pub const RESTART: &str = "Restart to Update";

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecCodeCopySelf(flags: u32, code: *mut *mut AnyObject) -> i32;
    fn SecCodeCopyDesignatedRequirement(code: &AnyObject, flags: u32, requirement: *mut *mut AnyObject) -> i32;
    fn SecCodeCheckValidity(code: &AnyObject, flags: u32, requirement: &AnyObject) -> i32;
    fn SecRequirementCreateWithString(text: &NSString, flags: u32, requirement: *mut *mut AnyObject) -> i32;
    fn SecStaticCodeCreateWithPath(path: &NSURL, flags: u32, code: *mut *mut AnyObject) -> i32;
    fn SecStaticCodeCheckValidity(code: &AnyObject, flags: u32, requirement: &AnyObject) -> i32;
}

unsafe extern "C" {
    fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Idle,
    Asking,
    Newest,
    Loading(String),
    /// It is on this Mac and takes over at the next start.
    Ready(String),
    Failed(&'static str),
}

thread_local! {
    static NOW: RefCell<State> = const { RefCell::new(State::Idle) };
    /// When the website was asked last, by the clock on the wall, because the other one stands still while the Mac sleeps.
    static ASKED: Cell<Option<u32>> = const { Cell::new(None) };
    static OPENED: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The person has heard that a new version is ready. After that only the button in the sidebar says so.
    static TOLD: Cell<bool> = const { Cell::new(false) };
    /// The settings asked, and they show how it goes.
    static BY_HAND: Cell<bool> = const { Cell::new(false) };
    /// The toast that says that the new version is on its way.
    static COMES: Cell<Option<u32>> = const { Cell::new(None) };
    /// What the program that takes the place of this one has to know.
    static ALONG: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
}

pub fn state() -> State {
    NOW.with_borrow(Clone::clone)
}

fn set(state: State) {
    NOW.set(state);
    crate::prefs::updated();
    crate::name_update(&menu_name());
}

/// What the entry in the menu does now.
pub fn menu_name() -> String {
    match state() {
        State::Ready(version) => format!("Restart to Update to {version}"),
        _ => "Check for Updates\u{2026}".into(),
    }
}

/// The version of the app around this program.
fn own_version() -> &'static str {
    static THIS: OnceLock<String> = OnceLock::new();
    THIS.get_or_init(|| {
        let version = NSBundle::mainBundle().objectForInfoDictionaryKey(ns_string!("CFBundleShortVersionString"));
        version.and_then(|version| version.downcast::<NSString>().ok()).map_or_else(|| VERSION.into(), |version| version.to_string())
    })
}

/// The app that this program lies in.
pub fn bundle() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    program.ancestors().nth(3).filter(|app| app.extension().is_some_and(|end| end == "app")).map(Path::to_path_buf)
}

/// macOS runs a download from a hidden place, and a disk image cannot be written to. Another disk can, and an app may live there.
pub fn is_elsewhere(app: &Path) -> bool {
    let path = app.to_string_lossy();
    path.contains("/AppTranslocation/") || path.starts_with("/Volumes/") && !app.parent().is_some_and(may_change)
}

fn may_change(folder: &Path) -> bool {
    // SAFETY: the path lives until the call is over.
    CString::new(folder.as_os_str().as_bytes()).is_ok_and(|folder| unsafe { libc::access(folder.as_ptr(), libc::W_OK) } == 0)
}

fn taken(code: i32, object: *mut AnyObject) -> Option<Retained<AnyObject>> {
    // SAFETY: a function of the Security framework that ends well gives an object that belongs to us, and null otherwise.
    unsafe { Retained::from_raw(object) }.filter(|_| code == 0)
}

fn this_code() -> Option<Retained<AnyObject>> {
    let mut code = null_mut();
    // SAFETY: as Apple's documentation shows it.
    taken(unsafe { SecCodeCopySelf(0, &raw mut code) }, code)
}

/// Whether this app is signed for the public. What was built from source is not, and nothing could take its place.
pub fn is_signed() -> bool {
    let mut rule = null_mut();
    let text = NSString::from_str("anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists");
    // SAFETY: as Apple's documentation shows it, and NSString is toll-free bridged.
    let rule = taken(unsafe { SecRequirementCreateWithString(&text, 0, &raw mut rule) }, rule);
    // SAFETY: both objects are of the kinds that the function takes.
    matches!((this_code(), rule), (Some(code), Some(rule)) if unsafe { SecCodeCheckValidity(&code, 0, &rule) } == 0)
}

/// The version of an app that may take the place of this one: signed by the same people under the same name, whole, and newer.
fn successor(app: &Path) -> Option<String> {
    const ALL_AND_STRICT: u32 = 1 | 1 << 3 | 1 << 4;
    let this = this_code()?;
    let (mut rule, mut code) = (null_mut(), null_mut());
    let path = NSString::from_str(&app.to_string_lossy());
    // SAFETY: as Apple's documentation shows it, and NSURL is toll-free bridged.
    let is_ours = unsafe {
        let rule = taken(SecCodeCopyDesignatedRequirement(&this, 0, &raw mut rule), rule)?;
        let code = taken(SecStaticCodeCreateWithPath(&NSURL::fileURLWithPath(&path), 0, &raw mut code), code)?;
        SecStaticCodeCheckValidity(&code, ALL_AND_STRICT, &rule) == 0
    };
    // The signature covers this file, so the version in it is true.
    let about = NSString::from_str(&app.join("Contents/Info.plist").to_string_lossy());
    // SAFETY: the file is a dictionary with texts as names, and what is no text is left out.
    let version = unsafe {
        let about: Option<Retained<AnyObject>> = msg_send![class!(NSDictionary), dictionaryWithContentsOfFile: &*about];
        let version: Option<Retained<AnyObject>> = msg_send![&about?, objectForKey: &*NSString::from_str("CFBundleShortVersionString")];
        version?.downcast::<NSString>().ok()?.to_string()
    };
    (is_ours && is_newer(&version, own_version())).then_some(version)
}

/// Why this copy does not update itself, in words for the person.
pub fn obstacle() -> Option<&'static str> {
    static OBSTACLE: OnceLock<Option<&'static str>> = OnceLock::new();
    *OBSTACLE.get_or_init(|| {
        let Some(app) = bundle() else { return Some("This copy runs without its app, so it does not update itself.") };
        if option("--data").is_some() && option("--updates").is_none() {
            return Some("A trial does not update itself.");
        }
        if !is_signed() {
            return Some("This copy was built from source, so it does not update itself.");
        }
        if is_elsewhere(&app) {
            return Some("Move Mailwoot to the Applications folder. From there it can keep itself up to date.");
        }
        (!app.parent().is_some_and(may_change)).then_some("Mailwoot may not change the folder that it is in. New versions are at mailwoot.com.")
    })
}

fn folder() -> PathBuf {
    let mut dir = PathBuf::new();
    with_mails(|mails| dir = mails.dir().join("update"));
    dir
}

fn app_in(dir: &Path) -> PathBuf {
    dir.join("new/Mailwoot.app")
}

/// Looks for a new version now and then, for as long as the program runs.
pub fn watch() {
    fn round() {
        // It came while something was being written, and nobody has opened the window since.
        if matches!(state(), State::Ready(_)) && is_unseen() {
            take_over();
        }
        look(FRESH);
        if settings::with(|settings| settings.auto_update) {
            crate::names::fetch();
        }
        after(AGAIN, round);
    }
    own_version();
    after(FIRST, round);
}

pub fn after(wait: Duration, then: impl FnOnce() + Send + 'static) {
    let _ = DispatchQueue::main().after(DispatchTime::try_from(wait).unwrap_or(DispatchTime::NOW), then);
}

/// The window came up. If there is a new version, the person gets it now and not after the next start.
pub fn opening() {
    OPENED.set(Some(Instant::now()));
    after(SOON, || {
        landed();
        BY_HAND.set(false);
        if let State::Ready(version) = state() { arrived(&version) } else { look(FRESH_WINDOW) }
    });
}

/// The person came back to Mailwoot.
pub fn opened() {
    if let State::Ready(version) = state() {
        tell(&version);
    } else if ASKED.get().is_some() {
        look(FRESH);
    }
}

/// Asks the website if its last answer is older than so many seconds.
fn look(fresh: u32) {
    if settings::with(|settings| settings.auto_update) && ASKED.get().is_none_or(|last| last.abs_diff(now()) >= fresh) {
        ask(false);
    }
}

/// The person wants to know whether there is a new version.
pub fn check() {
    ask(true);
}

/// Asks the website, and gets the new version if there is one.
fn ask(by_hand: bool) {
    if matches!(state(), State::Asking | State::Loading(_) | State::Ready(_)) {
        return;
    }
    BY_HAND.set(by_hand);
    ASKED.set(Some(now()));
    set(State::Asking);
    let dir = folder();
    std::thread::spawn(move || {
        // To look at the signature of this app takes a moment, so that happens here too.
        let state = if obstacle().is_some() { State::Idle } else { fetch(&dir).map_or_else(State::Failed, |version| version.map_or(State::Newest, State::Ready)) };
        DispatchQueue::main().exec_async(move || {
            crate::measure::log(&format!("update: {state:?}"));
            set(state.clone());
            match state {
                State::Ready(_) if is_unseen() => take_over(),
                State::Ready(version) => arrived(&version),
                _ => hush(),
            }
        });
    });
}

/// There is no window, so nobody is disturbed.
fn is_unseen() -> bool {
    let mut seen = false;
    with_window(|_| seen = true);
    !seen && quiet::on()
}

fn take_over() {
    if !crate::composer::busy() && !crate::drafts::is_coming() && install() {
        quiet::start_over(true);
    }
}

/// Whether the window opened only just now. When the last update did not work it does not count, or the window would come and go for ever.
fn is_opening(within: Duration) -> bool {
    let works = option("--updated").is_none_or(|before| is_newer(own_version(), &before));
    OPENED.get().is_some_and(|since| since.elapsed() < within) && works && option("--later").is_none()
}

/// Whether the window may go in a moment because a new version takes its place. It is known soon: without an answer nobody waits longer than this.
pub fn is_deciding() -> bool {
    let within = match state() {
        State::Idle if ASKED.get().is_none() => Duration::from_secs(3),
        State::Asking => Duration::from_secs(3),
        State::Loading(_) => OPENING,
        State::Ready(_) => Duration::from_secs(1),
        _ => return false,
    };
    settings::with(|settings| settings.auto_update) && is_opening(within)
}

/// Whether the toast that a new version is on its way is still there.
fn is_said() -> bool {
    toast::window().is_some() && COMES.get() == Some(toast::turn())
}

fn hush() {
    if is_said() {
        toast::hide();
    }
}

/// The new version is on this Mac.
fn arrived(version: &str) {
    // Nobody is surprised by it: it is the first moment, or the toast has said so.
    if !BY_HAND.get() && settings::with(|settings| settings.auto_update) && (is_opening(Duration::from_secs(3)) && toast::window().is_none() || is_opening(OPENING) && is_said()) && is_at_rest() {
        return restart();
    }
    hush();
    crate::offer(version);
    // Whoever asked in the settings has a button in front of them there.
    if BY_HAND.get() {
        TOLD.set(true);
    }
    tell(version);
}

/// Offers the new version. Not over another toast, which may be the only way to take something back.
fn tell(version: &str) {
    if TOLD.get() || !crate::is_looked_at() {
        return;
    }
    if toast::window().is_some() {
        return after(Duration::from_secs(5), || if let State::Ready(version) = state() { tell(&version) });
    }
    TOLD.set(true);
    say_ready(version);
    crate::measure::log("update: offered");
    // Trial only: presses it, or quits as the menu does.
    match option("--later").as_deref() {
        Some("press") => after(Duration::from_secs(2), toast::press),
        Some("quit") => after(Duration::from_secs(2), || if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).terminate(None);
        }),
        _ => {}
    }
}

pub fn say_comes(version: &str, seconds: f64) {
    toast::wait(&format!("Updating to Mailwoot {version}\u{2026}"), seconds);
    COMES.set(Some(toast::turn()));
}

pub fn say_ready(version: &str) {
    toast::show(&format!("Mailwoot {version} is ready"), Some((RESTART, Box::new(restart))), 12.0);
}

pub fn say_here(version: &str) {
    toast::show(&format!("Updated to Mailwoot {version}"), None, 5.0);
}

/// Lets the new version take over and shows the person where they were.
pub fn restart() {
    let mut along = vec!["--updated".into(), own_version().into()];
    with_window(|w| if w.window.isVisible() { along.extend(["--at".into(), w.spot()]) });
    ALONG.set(along);
    crate::restart();
}

/// What `restart` has for the next program.
pub fn along() -> Vec<String> {
    ALONG.take()
}

/// Says how it went, in the program that a new version has started.
fn landed() {
    thread_local! {
        static SAID: Cell<bool> = const { Cell::new(false) };
    }
    let Some(before) = option("--updated").filter(|_| !SAID.replace(true)) else { return };
    crate::measure::log(&format!("update: {before} became {}", own_version()));
    // The person had Mailwoot in front of them a moment ago.
    if !crate::is_looked_at() {
        crate::bring();
    }
    after(Duration::from_secs(1), || crate::measure::log(if crate::is_looked_at() { "update: in front" } else { "update: behind another app" }));
    if is_newer(own_version(), &before) {
        say_here(own_version());
    } else {
        TOLD.set(true);
        toast::warn("The update did not work. The new version is at mailwoot.com.");
    }
}

pub fn get(url: &str) -> Result<Option<Vec<u8>>, &'static str> {
    // Only a trial has such an address.
    if let Some(path) = url.strip_prefix("file://") {
        return if option("--updates").is_some() { std::fs::read(path).map(Some).map_err(|_| "The file of this trial is not there.") } else { Ok(None) };
    }
    let (send, (tell, hear)) = (net::sender(), channel());
    send(Request { method: Method::Get, url: url.into(), token: String::new(), kind: "", body: None, more: vec![] }, Box::new(move |reply| drop(tell.send(reply))));
    match hear.recv() {
        Ok(Reply::Answer(200, body)) => Ok(Some(body)),
        Ok(Reply::Answer(404, _)) => Ok(None),
        Ok(Reply::Answer(..)) => Err("mailwoot.com did not answer as expected. Mailwoot tries again later."),
        _ => Err("mailwoot.com could not be reached. Mailwoot tries again later."),
    }
}

fn fetch(dir: &Path) -> Result<Option<String>, &'static str> {
    const DISK: &str = "There is no room on this Mac for the new version.";
    // From an earlier start, or the old app after a change of places, which can go.
    if let Some(version) = successor(&app_in(dir)) {
        return Ok(Some(version));
    }
    let _ = std::fs::remove_dir_all(dir);
    let system = NSProcessInfo::processInfo().operatingSystemVersion();
    let system = format!("{}.{}.{}", system.majorVersion, system.minorVersion, system.patchVersion);
    let Some(answer) = get(&option("--updates").unwrap_or_else(|| ADDRESS.into()))? else { return Ok(None) };
    let Some(offer) = offer(&answer, own_version(), &system).map_err(|_| "mailwoot.com did not answer as expected. Mailwoot tries again later.")? else { return Ok(None) };
    let version = offer.version.clone();
    DispatchQueue::main().exec_async(move || {
        let left = OPENED.get().map_or(Duration::ZERO, |since| OPENING.saturating_sub(since.elapsed()));
        if is_opening(OPENING) && toast::window().is_none() && is_at_rest() {
            say_comes(&version, left.as_secs_f64());
        }
        set(State::Loading(version));
    });
    let zip = get(&offer.url)?.filter(|zip| is_it(&offer, zip.len(), net::sha256(zip))).ok_or("The new version did not arrive whole. Mailwoot tries again later.")?;
    let (new, file) = (dir.join("new"), dir.join("new.zip"));
    let unpack = || Command::new("/usr/bin/ditto").args(["-x", "-k"]).args([&file, &new]).status().is_ok_and(|how| how.success());
    let unpacked = std::fs::create_dir_all(&new).and_then(|()| std::fs::write(&file, zip)).is_ok() && unpack();
    let _ = std::fs::remove_file(&file);
    if let Some(version) = successor(&app_in(dir)).filter(|_| unpacked) {
        return Ok(Some(version));
    }
    // Half of it is of no use, and on a full disk it takes the last room.
    let _ = std::fs::remove_dir_all(dir);
    Err(if unpacked { "The new version does not carry the signature of Mailwoot, so it was thrown away." } else { DISK })
}

/// Lets the two apps change places in one step, so that there is a whole one at any moment. Says whether that happened.
pub fn install() -> bool {
    let State::Ready(_) = state() else { return false };
    let (Some(app), new) = (bundle(), app_in(&folder())) else { return false };
    if obstacle().is_some() || successor(&new).is_none() {
        return false;
    }
    let done = swap(&new, &app);
    crate::measure::log(if done { "update: in its place" } else { "update: could not change places" });
    done
}

pub fn swap(one: &Path, other: &Path) -> bool {
    const RENAME_SWAP: c_uint = 2;
    let path = |path: &Path| CString::new(path.as_os_str().as_bytes());
    let (Ok(one), Ok(other)) = (path(one), path(other)) else { return false };
    // SAFETY: both paths live until the call is over.
    unsafe { renamex_np(one.as_ptr(), other.as_ptr(), RENAME_SWAP) == 0 }
}
