//! The files that hang on a mail: looking at them, opening them and keeping them. They are fetched from Gmail when somebody wants them.
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use block2::RcBlock;
use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use engine::cited::Cited;
use engine::message::Attached;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, class, define_class, msg_send, sel};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSMenu, NSMenuItem, NSModalResponse, NSModalResponseOK, NSSavePanel, NSView, NSWorkspace};
use objc2_core_foundation::{CFData, CFRetained};
use objc2_core_graphics::CGImage;
use objc2_image_io::CGImageSource;
use objc2_foundation::{NSArray, NSDictionary, NSObject, NSObjectProtocol, NSString, NSURL};

use crate::{settings, toast, with_mails};

#[derive(Clone, Copy, PartialEq)]
pub enum Want {
    /// Only fetched, because somebody will likely ask for it in a moment.
    Ready,
    Look,
    Open,
    Save,
    SaveAs,
    /// All files of the mail, into the folder for downloads.
    SaveAll,
}

/// How far a file is. Its cards show it, in the mail and in the list.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Stage {
    /// Only Gmail has it.
    #[default]
    Away,
    /// Somebody wants it, and so many parts of a hundred are here.
    Coming(u8),
    /// It is here to look at.
    Here,
    /// The person keeps it in a folder.
    Saved,
    Failed,
}

#[derive(Clone, Default)]
struct Told {
    stage: Stage,
    /// Known once the mail was asked for. Until then only the names are here.
    size: u32,
    at: String,
    saved: PathBuf,
}

/// What the card of a file says: how far it is, and its size if that is known.
pub fn stage(mail: u32, n: usize) -> (Stage, Option<u32>) {
    TOLD.with_borrow(|told| told.get(&(mail, n)).map(|told| (told.stage, Some(told.size).filter(|size| *size > 0)))).unwrap_or_default()
}

/// The search that is open.
#[derive(Default)]
struct Open {
    marks: Vec<String>,
    /// The files that have its words, by the mail that stands for each conversation in the list.
    files: HashMap<u32, Vec<Cited>>,
    /// The conversations whose files the engine was asked to look through for the list that is shown now.
    asked: HashSet<u32>,
}

/// Another list is shown, for a search with these words or for none. What was found stays until the engine has looked again, because files are read
/// while a search is open.
pub fn search(marks: &[String]) {
    let old = OPEN.with_borrow_mut(|open| {
        open.asked.clear();
        if open.marks == marks { HashMap::new() } else { open.marks = marks.to_vec(); std::mem::take(&mut open.files) }
    });
    old.values().flatten().for_each(|one| say(one.mail, one.n));
}

/// Puts the files of the open search on the row of the conversation of `mail`. Says whether the engine has yet to look through its files.
pub fn cite(line: &mut engine::line::Line, mail: u32) -> bool {
    OPEN.with_borrow_mut(|open| {
        if open.marks.is_empty() || line.files.is_empty() {
            return false;
        }
        if let Some(cited) = open.files.get(&mail) {
            line.cite(cited, &open.marks);
        }
        open.asked.insert(mail)
    })
}

/// The engine has looked through the files of these conversations.
pub fn cited(marks: &[String], new: Vec<(u32, Vec<Cited>)>) {
    let (mut mails, mut files) = (vec![], vec![]);
    OPEN.with_borrow_mut(|open| {
        for (mail, cited) in new.into_iter().filter(|_| open.marks == marks) {
            if *open.files.get(&mail).map_or(&[][..], |old| old) == *cited {
                continue;
            }
            mails.push(mail);
            files.extend(cited.iter().map(|one| (one.mail, one.n)));
            files.extend(open.files.insert(mail, cited).into_iter().flatten().map(|one| (one.mail, one.n)));
        }
    });
    if !mails.is_empty() {
        crate::with_window(|w| w.list.cited(&mails));
        files.into_iter().for_each(|(mail, n)| say(mail, n));
    }
}

/// The card of this file in an open mail says something else now.
fn say(mail: u32, n: usize) {
    crate::reader::all().iter().for_each(|reader| reader.paper.file_changed(mail, n));
}

/// What this file says around the words of the open search, from the first of them on, and those words. `None` when it has none of them.
pub fn found_in(mail: u32, n: usize) -> Option<(String, Vec<String>)> {
    OPEN.with_borrow(|open| Some((open.files.values().flatten().find(|one| (one.mail, one.n) == (mail, n))?.from_word(), open.marks.clone())))
}

/// The second line of a card.
pub fn words(stage: Stage, size: Option<u32>, kind: &str) -> String {
    let with = |first: &str| size.map_or(first.into(), |size| format!("{first} \u{b7} {}", engine::compose::size(size as usize)));
    match stage {
        Stage::Away | Stage::Here => with(kind),
        Stage::Coming(0) => "Downloading\u{2026}".into(),
        Stage::Coming(percent) => format!("Downloading, {percent}%"),
        Stage::Saved => with("Saved"),
        Stage::Failed => "Not downloaded. Try again".into(),
    }
}

/// The files of a mail are about to be shown, and their cards say how large they are. The store knows that of what came with its text. For anything
/// older Gmail is asked once, and the paper makes room when it answers.
pub fn learn(mail: u32) {
    if !LEARNED.with_borrow_mut(|learned| learned.insert(mail)) {
        return;
    }
    let mut sizes = vec![];
    with_mails(|mails| sizes = mails.sizes(mail));
    if !sizes.is_empty() {
        return TOLD.with_borrow_mut(|told| sizes.into_iter().enumerate().for_each(|(n, size)| told.entry((mail, n)).or_default().size = size));
    }
    if crate::is_offline() {
        LEARNED.with_borrow_mut(|learned| learned.remove(&mail));
        return;
    }
    with_mails(|mails| mails.tell(Event::Whole(mail, Box::new(move |whole| {
        let files = whole.map(shown);
        DispatchQueue::main().exec_async(move || match files {
            Some(files) => {
                note(mail, &files);
                crate::reader::all().iter().for_each(|reader| reader.paper.sized(mail));
            }
            // The next look at this mail asks again.
            None => _ = LEARNED.with_borrow_mut(|learned| learned.remove(&mail)),
        });
    }))));
}

/// Whether this file is a photo that its card can show.
pub fn is_photo(name: &str) -> bool {
    matches!(&*engine::line::kind(name), "jpg" | "jpeg" | "png" | "gif" | "heic" | "heif" | "webp" | "tif" | "tiff" | "bmp" | "avif")
}

/// The cards of these photos are in sight. Each of them comes by itself when its mail stays open. Whoever only passes by on the way to another mail
/// fetches nothing.
pub fn sees(mail: u32, photos: impl Iterator<Item = usize>) {
    let new: Vec<usize> = SEEN.with_borrow_mut(|seen| {
        TOLD.with_borrow(|told| photos.filter(|n| told.get(&(mail, *n)).is_some_and(|told| (1..=EARLY).contains(&told.size)) && seen.insert((mail, *n))).collect())
    });
    // What was looked at before lies on this Mac and is there at once.
    let (here, new): (Vec<_>, Vec<_>) = new.into_iter().map(|n| (n, HERE.with_borrow(|here| here.get(&(mail, n)).cloned()).filter(|path| path.exists()))).partition(|one| one.1.is_some());
    here.into_iter().for_each(|(n, path)| show_small(mail, n, path.expect("only these are here")));
    if !new.is_empty() {
        crate::later(300, move || {
            let stays = is_shown(mail);
            for (n, _) in new {
                if stays { ahead(mail, n) } else { SEEN.with_borrow_mut(|seen| _ = seen.remove(&(mail, n))) }
            }
        });
    }
}

fn is_shown(mail: u32) -> bool {
    crate::reader::all().iter().any(|reader| reader.paper.shows(mail))
}

/// Another mail is open. The photos of the ones before go, because each takes more than half a megabyte.
pub fn let_go() {
    if PHOTOS.with_borrow(HashMap::is_empty) {
        return;
    }
    let gone: Vec<_> = PHOTOS.with_borrow(|photos| photos.keys().filter(|(mail, _)| !is_shown(*mail)).copied().collect());
    PHOTOS.with_borrow_mut(|photos| gone.iter().for_each(|which| _ = photos.remove(which)));
    SEEN.with_borrow_mut(|seen| gone.iter().for_each(|which| _ = seen.remove(which)));
}

/// How many dots the longer side of a photo has on its card, which is up to 220 points wide.
const DOTS: i64 = 480;

/// The photo on the card of a file, once it is here.
pub fn photo(mail: u32, n: usize) -> Option<CFRetained<CGImage>> {
    PHOTOS.with_borrow(|photos| photos.get(&(mail, n)).cloned())
}

/// Brings a photo down to the size of its card, away from the thread of the window.
fn show_small(mail: u32, n: usize, path: PathBuf) {
    if !SEEN.with_borrow(|seen| seen.contains(&(mail, n))) || photo(mail, n).is_some() {
        return;
    }
    DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(DispatchQoS::Utility)).exec_async(move || {
        let Some(small) = std::fs::read(path).ok().and_then(|bytes| {
            // SAFETY: the source keeps the data.
            let source = unsafe { CGImageSource::with_data(&CFData::from_bytes(&bytes), None) }?;
            crate::pictures::small(&source, 0, DOTS)
        }) else { return };
        DispatchQueue::main().exec_async(move || {
            if !is_shown(mail) {
                return SEEN.with_borrow_mut(|seen| _ = seen.remove(&(mail, n)));
            }
            PHOTOS.with_borrow_mut(|photos| photos.insert((mail, n), small));
            crate::reader::all().iter().filter(|reader| reader.paper.shows(mail)).for_each(|reader| crate::touch::fade(&reader.paper));
        });
    });
}

/// A small picture of a photo that somebody is about to send.
pub fn shrink(bytes: Vec<u8>, then: impl FnOnce(CFRetained<CGImage>) + Send + 'static) {
    DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(DispatchQoS::Utility)).exec_async(move || {
        // SAFETY: the source keeps the data.
        let source = unsafe { CGImageSource::with_data(&CFData::from_bytes(&bytes), None) };
        if let Some(small) = source.and_then(|source| crate::pictures::small(&source, 0, 120)) {
            DispatchQueue::main().exec_async(move || then(small));
        }
    });
}

/// Opens a file that is attached to a mail being written. The app gets a copy, so what is sent stays as it was attached.
pub fn open_copy(name: &str, bytes: &[u8]) {
    let folder = std::env::temp_dir().join("mailwoot/writing");
    let path = folder.join(plain(name));
    match std::fs::create_dir_all(&folder).and_then(|()| write(&path, bytes)) {
        Ok(()) => _ = NSWorkspace::sharedWorkspace().openURL(&url(&path)),
        Err(trouble) => crate::say("The file could not be opened", &trouble.to_string(), None),
    }
}

/// The menu of a file.
const MENU: [(&str, Want); 5] = [("Open", Want::Open), ("Quick Look", Want::Look), ("Save to Downloads", Want::Save), ("Save As\u{2026}", Want::SaveAs), ("Save All to Downloads", Want::SaveAll)];

/// The same under the right button wherever a file has a card. The view has to answer to `doFile:` with `chosen`.
pub fn menu(view: &NSView, mail: u32, n: usize) -> Retained<NSMenu> {
    let mtm = view.mtm();
    let menu = NSMenu::new(mtm);
    for (tag, (name, _)) in MENU.iter().enumerate() {
        // SAFETY: the views that ask for this have the method, it takes the item, and any object may be kept with one.
        let item = unsafe {
            let item = NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(name), Some(sel!(doFile:)), &NSString::new());
            item.setTarget(Some(view));
            item.setRepresentedObject(Some(&NSString::from_str(&format!("{mail} {n}"))));
            item
        };
        item.setTag(tag as isize);
        menu.addItem(&item);
    }
    menu
}

pub fn chosen(item: &NSMenuItem) {
    let about = item.representedObject().and_then(|about| about.downcast::<NSString>().ok()).map(|about| about.to_string()).unwrap_or_default();
    if let Some((mail, n)) = about.split_once(' ').and_then(|(mail, n)| Some((mail.parse().ok()?, n.parse().ok()?))) {
        get(mail, n, MENU[item.tag() as usize].1);
    }
}

/// The files that have a card, in the order of their cards.
fn shown(whole: &engine::message::Message) -> Vec<Attached> {
    whole.files().into_iter().filter(|file| file.id.is_empty() && !file.name.is_empty() && !file.kind.eq_ignore_ascii_case("text/calendar")).collect()
}

fn note(mail: u32, files: &[Attached]) {
    files.iter().enumerate().for_each(|(n, file)| tell(mail, n, |told| (told.size, told.at) = (file.size, file.at.clone())));
}

/// How large the first `count` files of a mail are together. `None` as long as one is not known.
pub fn together(mail: u32, count: usize) -> Option<usize> {
    TOLD.with_borrow(|told| (0..count).map(|n| told.get(&(mail, n)).map(|told| told.size as usize).filter(|size| *size > 0)).sum())
}

/// The cards of this file are drawn again only when they say something else.
fn tell(mail: u32, n: usize, change: impl FnOnce(&mut Told)) {
    let other = TOLD.with_borrow_mut(|told| {
        let told = told.entry((mail, n)).or_default();
        let was = (told.stage, told.size);
        change(told);
        was != (told.stage, told.size)
    });
    if other {
        crate::reader::all().iter().for_each(|reader| reader.paper.file_changed(mail, n));
        crate::with_window(|w| w.list.file_changed(mail));
    }
}

/// The card shows in the next frame that its file comes, and from then on how much of it is here.
fn coming(mail: u32, n: usize) {
    tell(mail, n, |told| told.stage = Stage::Coming(0));
    if !FOLLOWS.replace(true) {
        crate::later(80, follow);
    }
}

fn follow() {
    let going: Vec<_> = TOLD.with_borrow(|told| told.iter().filter(|(_, told)| matches!(told.stage, Stage::Coming(_))).map(|(which, told)| (*which, told.at.clone(), told.size)).collect());
    FOLLOWS.set(!going.is_empty());
    if going.is_empty() {
        return;
    }
    for ((mail, n), at, size) in going.into_iter().filter(|(_, at, _)| !at.is_empty()) {
        let Some((here, all)) = crate::net::received(&at) else { continue };
        // Gmail sends a file as text, which is a third longer.
        let all = all.unwrap_or(i64::from(size) * 4 / 3).max(1);
        let percent = (here * 100 / all).clamp(0, 99) as u8;
        tell(mail, n, |told| if matches!(told.stage, Stage::Coming(was) if was < percent) { told.stage = Stage::Coming(percent) });
    }
    crate::later(80, follow);
}

/// Keeps a file in the folder for downloads, or shows it there if it was kept already.
pub fn keep(mail: u32, n: usize) {
    let saved = TOLD.with_borrow(|told| told.get(&(mail, n)).filter(|told| told.stage == Stage::Saved).map(|told| told.saved.clone())).filter(|path| path.exists());
    match saved {
        Some(path) => reveal(&[path]),
        None => get(mail, n, Want::Save),
    }
}

/// Larger files are only fetched when somebody asks for them.
const EARLY: u32 = 20 << 20;

/// Fetches file `n` of a mail and does with it what the person wants. The files count as the cards do.
pub fn get(mail: u32, n: usize, want: Want) {
    if want == Want::SaveAll {
        // It goes when all of them are there, however long that takes.
        toast::wait("Fetching\u{2026}", 900.0);
        return fetch(mail, n, want);
    }
    // It was looked at before, or fetched when the pointer came near.
    if let Some(path) = HERE.with_borrow(|here| here.get(&(mail, n)).cloned()).filter(|path| path.exists()) {
        if matches!(want, Want::Look | Want::Open) {
            return opened(mail, n, path, want);
        }
        if let Ok(bytes) = std::fs::read(&path) {
            return here(mail, n, &path.file_name().unwrap_or_default().to_string_lossy(), &bytes, want);
        }
    }
    coming(mail, n);
    // It is on its way already.
    if matches!(want, Want::Look | Want::Open) && COMING.with_borrow_mut(|coming| coming.get_mut(&(mail, n)).map(|now| *now = want)).is_some() {
        return;
    }
    fetch(mail, n, want);
}

/// Fetches a file before anybody asks, so that it opens at once.
pub fn ahead(mail: u32, n: usize) {
    if !HERE.with_borrow(|here| here.contains_key(&(mail, n))) && !COMING.with_borrow(|coming| coming.contains_key(&(mail, n))) && !crate::is_offline() {
        fetch(mail, n, Want::Ready);
    }
}

fn fetch(mail: u32, n: usize, want: Want) {
    if matches!(want, Want::Ready | Want::Look | Want::Open) {
        COMING.with_borrow_mut(|coming| coming.insert((mail, n), want));
    }
    with_mails(|mails| mails.tell(Event::Whole(mail, Box::new(move |whole| {
        let files = whole.map(shown);
        DispatchQueue::main().exec_async(move || {
            let Some(files) = files else { return failed(mail, n, want) };
            note(mail, &files);
            if want == Want::SaveAll && !files.is_empty() {
                COUNT.set((files.len(), vec![], None));
                (0..files.len()).for_each(|n| coming(mail, n));
                files.into_iter().enumerate().for_each(|(n, file)| bytes(mail, n, file, want));
            } else if let Some(file) = files.into_iter().nth(n) {
                if now(mail, n, want) == Want::Ready && file.size > EARLY {
                    COMING.with_borrow_mut(|coming| coming.remove(&(mail, n)));
                } else {
                    bytes(mail, n, file, want);
                }
            } else {
                failed(mail, n, want);
            }
        });
    }))));
}

thread_local! {
    /// What is known about files that somebody pointed at or asked for, until the program ends.
    static TOLD: RefCell<HashMap<(u32, usize), Told>> = RefCell::default();
    static OPEN: RefCell<Open> = RefCell::default();
    /// The mails whose files were asked for their size.
    static LEARNED: RefCell<HashSet<u32>> = RefCell::default();
    /// The photos that were asked for because their cards were in sight, and the ones that are here.
    static SEEN: RefCell<HashSet<(u32, usize)>> = RefCell::default();
    static PHOTOS: RefCell<HashMap<(u32, usize), CFRetained<CGImage>>> = RefCell::default();
    /// Something looks how far they are, as long as one is on its way.
    static FOLLOWS: Cell<bool> = const { Cell::new(false) };
    /// How many files are still to come, the ones that were saved, and why one was not.
    static COUNT: RefCell<(usize, Vec<PathBuf>, Option<(&'static str, String)>)> = const { RefCell::new((0, vec![], None)) };
    /// Files that were fetched to look at them, until the program ends.
    static HERE: RefCell<BTreeMap<(u32, usize), PathBuf>> = const { RefCell::new(BTreeMap::new()) };
    /// The ones on their way, and what the person wants with each by now.
    static COMING: RefCell<HashMap<(u32, usize), Want>> = RefCell::default();
    /// The mail whose files the panel of Quick Look shows.
    static SHOWN: RefCell<Option<(u32, Retained<Source>)>> = const { RefCell::new(None) };
}

/// What the person wants by now with a file that was asked for.
fn now(mail: u32, n: usize, want: Want) -> Want {
    COMING.with_borrow(|coming| coming.get(&(mail, n)).copied()).filter(|_| want == Want::Ready).unwrap_or(want)
}

fn failed(mail: u32, n: usize, want: Want) {
    let want = now(mail, n, want);
    COMING.with_borrow_mut(|coming| coming.remove(&(mail, n)));
    if want == Want::Ready {
        return;
    }
    if want != Want::SaveAll || COUNT.with_borrow(|(left, ..)| *left > 0) {
        tell(mail, n, |told| told.stage = Stage::Failed);
    }
    let why = if crate::is_offline() { "This Mac is offline. Try again when it is online." } else { "The mail service did not answer. Please try again in a moment." };
    gone_wrong("The file could not be fetched", why.into(), want);
}

/// One word about it, also when several files of a mail were asked for.
fn gone_wrong(what: &'static str, why: String, want: Want) {
    if want == Want::SaveAll && COUNT.with_borrow(|(left, ..)| *left > 0) {
        return one_more(Err((what, why)));
    }
    if want == Want::SaveAll {
        toast::hide();
    }
    crate::say(what, &why, None);
}

/// Another one of all files of a mail is done. After the last one the person hears how it went.
fn one_more(how: Result<PathBuf, (&'static str, String)>) {
    let done = COUNT.with_borrow_mut(|(left, saved, wrong)| {
        *left = left.saturating_sub(1);
        match how {
            Ok(path) => saved.push(path),
            Err(why) => *wrong = Some(why),
        }
        (*left == 0).then(|| (std::mem::take(saved), wrong.take()))
    });
    let Some((paths, wrong)) = done else { return };
    toast::hide();
    if !paths.is_empty() {
        saved(paths);
    }
    if let Some((what, why)) = wrong {
        crate::say(what, &why, None);
    }
}

fn bytes(mail: u32, n: usize, file: Attached, want: Want) {
    if file.at.is_empty() {
        return here(mail, n, &file.name, &file.here, want);
    }
    let Attached { name, at, .. } = file;
    with_mails(|mails| mails.tell(Event::Bytes(mail, at, Box::new(move |bytes| DispatchQueue::main().exec_async(move || match bytes {
        Some(bytes) => here(mail, n, &name, &bytes, want),
        None => failed(mail, n, want),
    })))));
}

/// A name from a mail may try to lead out of the folder.
fn plain(name: &str) -> String {
    let name: String = name.chars().map(|c| if c == '/' || c == ':' || c.is_control() { '-' } else { c }).collect();
    let name = name.trim_start_matches('.').trim();
    if name.is_empty() { "File".into() } else { name.into() }
}

/// Writes a file as one that came from outside, so that macOS asks before it runs anything in it.
fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, bytes)?;
    let mark = format!("0083;{:x};Mailwoot;", engine::when::now());
    if let Ok(path) = CString::new(path.as_os_str().as_bytes()) {
        // SAFETY: the strings end with a zero and live for the call, and the length is the one of the mark.
        unsafe { libc::setxattr(path.as_ptr(), c"com.apple.quarantine".as_ptr(), mark.as_ptr().cast(), mark.len(), 0, 0) };
    }
    Ok(())
}

pub fn keep_image(image: &CGImage) {
    let picture = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), image);
    // SAFETY: no settings go along, so nothing in them can have a wrong type.
    let bytes = unsafe { picture.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) };
    let path = free(&downloads(), "Image.png");
    if bytes.is_some_and(|bytes| std::fs::write(&path, bytes.to_vec()).is_ok()) {
        toast::show("Image saved", Some(("Show in Finder", Box::new(move || reveal(std::slice::from_ref(&path))))), 6.0);
    } else {
        toast::warn("The image could not be saved. Look at the folder for attachments in Settings.");
    }
}

pub fn downloads() -> PathBuf {
    let chosen = settings::with(|settings| settings.download_folder.clone());
    if chosen.is_empty() { PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Downloads") } else { chosen.into() }
}

/// "Offer.pdf", or "Offer 2.pdf" when there is one already.
fn free(folder: &Path, name: &str) -> PathBuf {
    let (stem, end) = name.rsplit_once('.').map_or((name, String::new()), |(stem, end)| (stem, format!(".{end}")));
    (1..).map(|n| folder.join(if n == 1 { name.to_string() } else { format!("{stem} {n}{end}") })).find(|path| !path.exists()).expect("some number is free")
}

fn here(mail: u32, n: usize, name: &str, bytes: &[u8], want: Want) {
    let (name, want) = (plain(name), now(mail, n, want));
    let not_saved = |trouble: std::io::Error| {
        tell(mail, n, |told| told.stage = Stage::Failed);
        gone_wrong("The file could not be saved", trouble.to_string(), want);
    };
    let kept = move |path: &Path| tell(mail, n, |told| (told.stage, told.saved) = (Stage::Saved, path.into()));
    match want {
        Want::Ready | Want::Look | Want::Open => {
            COMING.with_borrow_mut(|coming| coming.remove(&(mail, n)));
            let folder = std::env::temp_dir().join(format!("mailwoot/{mail}/{n}"));
            let path = folder.join(&name);
            if let Err(trouble) = std::fs::create_dir_all(&folder).and_then(|()| write(&path, bytes)) {
                if want != Want::Ready {
                    not_saved(trouble);
                }
                return;
            }
            HERE.with_borrow_mut(|here| here.insert((mail, n), path.clone()));
            show_small(mail, n, path.clone());
            tell(mail, n, |told| {
                told.size = bytes.len() as u32;
                // Fetched ahead, while the person has asked to keep it: that one is still on its way.
                if want != Want::Ready || !matches!(told.stage, Stage::Coming(_)) {
                    told.stage = if told.saved.exists() { Stage::Saved } else { Stage::Here };
                }
            });
            if want != Want::Ready {
                opened(mail, n, path, want);
            }
        }
        Want::Save | Want::SaveAll => {
            let folder = downloads();
            let path = free(&folder, &name);
            if let Err(trouble) = std::fs::create_dir_all(&folder).and_then(|()| write(&path, bytes)) {
                return not_saved(trouble);
            }
            kept(&path);
            if want == Want::Save {
                return saved(vec![path]);
            }
            one_more(Ok(path));
        }
        Want::SaveAs => {
            // Nothing is on its way any more, whatever the person answers.
            tell(mail, n, |told| told.stage = if told.saved.exists() { Stage::Saved } else if HERE.with_borrow(|here| here.contains_key(&(mail, n))) { Stage::Here } else { Stage::Away });
            let Some(mtm) = MainThreadMarker::new() else { return };
            let panel = NSSavePanel::savePanel(mtm);
            panel.setNameFieldStringValue(&NSString::from_str(&name));
            panel.setDirectoryURL(Some(&url(&downloads())));
            let (bytes, chosen) = (bytes.to_vec(), panel.clone());
            let done = RcBlock::new(move |button: NSModalResponse| {
                let path = chosen.URL().and_then(|url| url.path()).filter(|_| button == NSModalResponseOK);
                let Some(path) = path.map(|path| PathBuf::from(path.to_string())) else { return };
                match write(&path, &bytes) {
                    Ok(()) => kept(&path),
                    Err(trouble) => crate::say("The file could not be saved", &trouble.to_string(), None),
                }
            });
            crate::with_window(|w| panel.beginSheetModalForWindow_completionHandler(&w.window, &done));
        }
    }
}

fn opened(mail: u32, n: usize, path: PathBuf, want: Want) {
    if want == Want::Look { look(mail, n) } else { _ = NSWorkspace::sharedWorkspace().openURL(&url(&path)) }
}

/// The files of a mail that are on this Mac, in the order of their cards.
fn beside(mail: u32) -> Vec<(usize, PathBuf)> {
    HERE.with_borrow(|here| here.range((mail, 0)..=(mail, usize::MAX)).map(|((_, n), path)| (*n, path.clone())).collect())
}

fn reveal(paths: &[PathBuf]) {
    let all: Vec<_> = paths.iter().map(|path| url(path)).collect();
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&all));
}

fn saved(paths: Vec<PathBuf>) {
    let words = if let [path] = &paths[..] { format!("Saved {}", path.file_name().unwrap_or_default().to_string_lossy()) } else { format!("Saved {} files", paths.len()) };
    let show = move || reveal(&paths);
    if settings::with(|settings| settings.open_folder_after_download) {
        show();
    }
    toast::show(&words, Some(("Show", Box::new(show))), 6.0);
}

pub fn url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

define_class!(
    // SAFETY: NSObject has no conditions for subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailLookSource"]
    pub struct Source;

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Source {}

    impl Source {
        #[unsafe(method(numberOfPreviewItemsInPreviewPanel:))]
        fn count(&self, _panel: *mut AnyObject) -> isize {
            SHOWN.with_borrow(|shown| shown.as_ref().map_or(0, |(mail, _)| beside(*mail).len() as isize))
        }

        #[unsafe(method_id(previewPanel:previewItemAtIndex:))]
        fn item(&self, _panel: *mut AnyObject, n: isize) -> Option<Retained<NSURL>> {
            SHOWN.with_borrow(|shown| shown.as_ref().and_then(|(mail, _)| beside(*mail).get(n as usize).map(|(_, path)| url(path))))
        }
    }
);

/// Opens the panel of Quick Look with this file. The arrow keys go to the other files of the mail that are here. The panel asks the view that has the keyboard who fills it, and that one calls `fill`.
fn look(mail: u32, n: usize) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    // SAFETY: the usual way to make an object.
    let source: Retained<Source> = unsafe { msg_send![Source::alloc(mtm), init] };
    SHOWN.set(Some((mail, source)));
    let at = beside(mail).iter().position(|(one, _)| *one == n).unwrap_or(0) as isize;
    crate::reader::with_front(|reader| {
        if let Some(window) = reader.paper.window() {
            window.makeFirstResponder(Some(&reader.paper));
        }
    });
    // Quick Look stands alone since macOS 12 or so. Before that it was a part of Quartz.
    if !crate::library("QuickLookUI") && !crate::library("Quartz") {
        return;
    }
    // SAFETY: the types are the ones in Apple's documentation.
    unsafe {
        let panel: Option<Retained<AnyObject>> = msg_send![class!(QLPreviewPanel), sharedPreviewPanel];
        if let Some(panel) = panel {
            let () = msg_send![&panel, makeKeyAndOrderFront: None::<&AnyObject>];
            let () = msg_send![&panel, reloadData];
            let () = msg_send![&panel, setCurrentPreviewItemIndex: at];
        }
    }
}

/// For trials: whether the panel of Quick Look is open.
pub fn looks() -> bool {
    // SAFETY: the types are the ones in Apple's documentation, and the class is only asked once somebody loaded it.
    objc2::runtime::AnyClass::get(c"QLPreviewPanel").is_some_and(|panel| unsafe { msg_send![panel, sharedPreviewPanelExists] })
        && unsafe {
            let panel: Option<Retained<AnyObject>> = msg_send![class!(QLPreviewPanel), sharedPreviewPanel];
            panel.is_some_and(|panel| msg_send![&panel, isVisible])
        }
}

pub fn stop_looking() {
    if looks() {
        // SAFETY: as above.
        unsafe {
            let panel: Option<Retained<AnyObject>> = msg_send![class!(QLPreviewPanel), sharedPreviewPanel];
            panel.inspect(|panel| { let () = msg_send![panel, orderOut: None::<&AnyObject>]; });
        }
    }
}

pub fn fill(panel: &AnyObject) {
    SHOWN.with_borrow(|shown| if let Some((_, source)) = shown {
        // SAFETY: the source has the two methods that the panel calls, and it is kept until another one takes its place.
        let () = unsafe { msg_send![panel, setDataSource: &**source] };
    });
}

/// What was only opened to look at it goes when the program starts again.
pub fn tidy() {
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("mailwoot"));
}


