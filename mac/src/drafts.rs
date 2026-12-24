//! The language models that write drafts of answers on this Mac. Qwen is asked first where it is, because it knows more languages and minds
//! the notes better, and the one that comes with macOS where it is not. Qwen is here only after the person asked for it: getting it, throwing it away, and one draft at a time. `engine::draft` does the work.
use crate::{composer, option, prefs, toast, with_mails};
use dispatch2::DispatchQueue;
use engine::draft::{self, Ask, Piece};
use objc2_foundation::{NSBundle, NSProcessInfo};
use std::cell::{Cell, RefCell};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Missing,
    /// So many of a hundred parts are here.
    Coming(u64),
    Here,
    Failed(&'static str),
}

/// With less memory the Mac would have to put other apps aside for the model.
const MEMORY: u64 = 8 << 30;
/// So much stays free on the disk, because the mail needs room too.
const SPARE: u64 = 2 << 30;

thread_local! {
    static STATE: Cell<Option<State>> = const { Cell::new(None) };
    static COMING: RefCell<Option<(Arc<AtomicBool>, JoinHandle<()>)>> = const { RefCell::new(None) };
    /// The tour plays the model with a script, on every Mac alike.
    static PLAYED: Cell<bool> = const { Cell::new(false) };
}

fn dir() -> PathBuf {
    let mut dir = PathBuf::new();
    with_mails(|mails| dir = mails.dir().join("model"));
    // A trial brings one that needs no download.
    option("--model").map_or(dir, PathBuf::from)
}

fn memory() -> u64 {
    NSProcessInfo::processInfo().physicalMemory()
}

/// The Qwen for this Mac.
fn model() -> &'static Piece {
    draft::model(memory())
}

/// Whether this Mac can do it at all.
pub fn can() -> bool {
    memory() >= MEMORY
}

/// The program that asks the model of macOS (mac/apple.swift). It stands in the app when that was put together on a Mac with Xcode.
fn helper() -> Option<PathBuf> {
    let place = PathBuf::from(NSBundle::mainBundle().bundlePath().to_string()).join("Contents/Helpers/apple");
    (!PLAYED.get() && NSProcessInfo::processInfo().operatingSystemVersion().majorVersion >= 26 && place.is_file()).then_some(place)
}

/// Whether a draft can begin without a download. The model of macOS says only then whether it knows the language.
pub fn may_begin() -> bool {
    state() == State::Here || helper().is_some()
}

/// As people read it, in thousands as macOS counts.
pub fn size() -> String {
    format!("{:.1} GB", draft::size(model()) as f64 / 1e9)
}

pub fn state() -> State {
    STATE.get().unwrap_or_else(|| {
        let state = if draft::is_here(&dir(), model()) { State::Here } else { State::Missing };
        STATE.set(Some(state));
        state
    })
}

fn set(state: State) {
    let before = STATE.replace(Some(state));
    match (before, state) {
        (_, State::Coming(part)) if matches!(before, Some(State::Coming(_))) => prefs::model_comes(part),
        _ => prefs::updated(),
    }
}

/// Starts the download, or goes on with it.
pub fn get() {
    if COMING.with_borrow(|coming| coming.as_ref().is_some_and(|(_, work)| !work.is_finished())) || state() == State::Here {
        return;
    }
    let (dir, model, stop) = (dir(), model(), Arc::new(AtomicBool::new(false)));
    if free(&dir).is_some_and(|free| free < draft::size(model) + SPARE) {
        return set(State::Failed(draft::DISK));
    }
    set(State::Coming(0));
    let mine = stop.clone();
    let work = std::thread::spawn(move || {
        let last = Cell::new(0);
        let end = draft::fetch(&dir, model, &mine, &|here| {
            let part = here * 100 / draft::size(model);
            if part != last.replace(part) {
                DispatchQueue::main().exec_async(move || if matches!(state(), State::Coming(_)) { set(State::Coming(part)) });
            }
        });
        // A copy of it in every backup would only take room.
        let _ = Command::new("/usr/bin/tmutil").arg("addexclusion").arg(&dir).stdout(Stdio::null()).stderr(Stdio::null()).status();
        DispatchQueue::main().exec_async(move || match end {
            Ok(()) => {
                set(State::Here);
                toast::show("Mailwoot can write drafts in more languages now. Press Draft Reply in an answer.", None, 6.0);
            }
            Err("") => set(State::Missing),
            Err(why) => set(State::Failed(why)),
        });
    });
    COMING.set(Some((stop, work)));
}

/// How many bytes are free where the mail lies. The folder of the model may not be there yet.
fn free(dir: &std::path::Path) -> Option<u64> {
    let path = CString::new(dir.parent()?.as_os_str().as_bytes()).ok()?;
    // SAFETY: the path ends with a zero, and the numbers are ours to write to.
    unsafe {
        let mut about: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(path.as_ptr(), &mut about) == 0).then(|| u64::from(about.f_bavail) * about.f_frsize)
    }
}

/// What has come stays for the next time.
pub fn stop() {
    COMING.with_borrow(|coming| if let Some((stop, _)) = coming { stop.store(true, Ordering::Relaxed) });
}

/// The program ends, so the download has to end before it.
pub fn leave() {
    stop();
    if let Some((_, work)) = COMING.take() {
        let _ = work.join();
    }
}

pub fn is_coming() -> bool {
    matches!(STATE.get(), Some(State::Coming(_)))
}

/// Takes the model from the disk.
pub fn remove() {
    leave();
    let _ = std::fs::remove_dir_all(dir());
    set(State::Missing);
}

/// Writes one draft for the answer with this marker, which hears of it word by word. Whoever sets what comes back stops it.
pub fn write(marker: String, ask: Ask) -> Arc<AtomicBool> {
    let (dir, model, helper, stop) = (dir(), model(), helper(), Arc::new(AtomicBool::new(false)));
    let mine = stop.clone();
    std::thread::spawn(move || {
        let tell = |text: &str| {
            let (marker, mine, text) = (marker.clone(), mine.clone(), text.to_string());
            DispatchQueue::main().exec_async(move || composer::drafted(&marker, &mine, &text, None));
        };
        let end = draft::write(&dir, model, &ask, &mine, &tell).or_else(|why| {
            let apple = helper.map_or(Ok(None), |helper| draft::apple(&helper, &ask, &mine, &tell));
            apple.ok().flatten().ok_or(why)
        });
        DispatchQueue::main().exec_async(move || composer::drafted(&marker, &mine, "", Some(end)));
    });
    stop
}

/// For the tour: a script that writes as slowly as a model does.
pub fn stand_in() {
    STATE.set(None);
    PLAYED.set(true);
    let words = "cat >/dev/null; for word in Hi there, thank you. Thursday at three is fine. See you then.; do printf '%s ' $word; sleep 0.12; done; echo '[end of text]'";
    if let Err(why) = draft::stand_in(&dir(), model(), words) {
        eprintln!("no stand-in for the model: {why}");
    }
}

/// `--draft-race <mails.json>`: lets the model of macOS answer invented mails, and Qwen too when `--model` names a folder for it, so that their speed on
/// this Mac is known. What is not in that folder is fetched.
pub fn race(mails: &str) {
    let Ok(Ok(mails)) = std::fs::read(mails).map(|text| serde_json::from_slice::<Vec<serde_json::Value>>(&text)) else { return eprintln!("no mails in {mails}") };
    let (go, dir) = (AtomicBool::new(false), option("--model").map(PathBuf::from));
    if let Some(Err(why)) = dir.as_ref().map(|dir| draft::fetch(dir, model(), &go, &|_| {})) {
        return eprintln!("{why}");
    }
    for mail in &mails {
        let text = |name: &str| mail[name].as_str().unwrap_or_default();
        let ask = draft::ask(text("me"), text("from"), text("mail"), text("notes"));
        let time = |who: &str, write: &dyn Fn(&dyn Fn(&str)) -> String| {
            let (start, first) = (std::time::Instant::now(), Cell::new(None));
            let end = write(&|_| first.set(first.get().or(Some(start.elapsed()))));
            println!("{} | {who} | first word {:.2} s, all {:.2} s\n{end}\n", text("what"), first.get().unwrap_or_default().as_secs_f32(), start.elapsed().as_secs_f32());
        };
        if let Some(helper) = helper() {
            time("macOS", &|tell| draft::apple(&helper, &ask, &go, tell).map_or_else(str::to_string, |text| text.unwrap_or_else(|| "not for this model".into())));
        }
        if let Some(dir) = &dir {
            time("Qwen", &|tell| draft::write(dir, model(), &ask, &go, tell).unwrap_or_else(str::to_string));
        }
    }
}
