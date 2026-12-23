//! The files that hang on a mail: looking at them, opening them and keeping them. They are fetched from Gmail when somebody wants them.
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use block2::RcBlock;
use dispatch2::DispatchQueue;
use engine::message::Attached;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, class, define_class, msg_send};
use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSSavePanel, NSWorkspace};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString, NSURL};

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

/// Larger ones are only fetched when somebody asks for them.
const EARLY: u32 = 20 << 20;

/// Fetches file `n` of a mail and does with it what the person wants. The files count as the cards do.
pub fn get(mail: u32, n: usize, want: Want) {
    if matches!(want, Want::Look | Want::Open) {
        // It was looked at before, or fetched when the pointer came near.
        if let Some(path) = HERE.with_borrow(|here| here.get(&(mail, n)).cloned()).filter(|path| path.exists()) {
            return opened(mail, n, path, want);
        }
        // It is on its way already.
        if COMING.with_borrow_mut(|coming| coming.get_mut(&(mail, n)).map(|now| *now = want)).is_some() {
            return wait();
        }
    }
    wait();
    fetch(mail, n, want);
}

/// Fetches a file before anybody asks, so that it opens at once.
pub fn ahead(mail: u32, n: usize) {
    if !HERE.with_borrow(|here| here.contains_key(&(mail, n))) && !COMING.with_borrow(|coming| coming.contains_key(&(mail, n))) && !crate::is_offline() {
        fetch(mail, n, Want::Ready);
    }
}

/// It goes when the file is there, however long that takes.
fn wait() {
    toast::show("Fetching\u{2026}", None, 900.0);
}

fn fetch(mail: u32, n: usize, want: Want) {
    if matches!(want, Want::Ready | Want::Look | Want::Open) {
        COMING.with_borrow_mut(|coming| coming.insert((mail, n), want));
    }
    with_mails(|mails| mails.tell(Event::Whole(mail, Box::new(move |whole| {
        let files = whole.map(|whole| whole.files().into_iter().filter(|file| file.id.is_empty() && !file.name.is_empty() && !file.kind.eq_ignore_ascii_case("text/calendar")).collect::<Vec<_>>());
        DispatchQueue::main().exec_async(move || {
            let Some(files) = files else { return failed(mail, n, want) };
            if want == Want::SaveAll && !files.is_empty() {
                COUNT.set((files.len(), vec![], None));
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
    let why = if crate::is_offline() { "This Mac is offline. Try again when it is online." } else { "Gmail did not answer. Please try again in a moment." };
    gone_wrong("The file could not be fetched", why.into(), want);
}

/// One word about it, also when several files of a mail were asked for.
fn gone_wrong(what: &'static str, why: String, want: Want) {
    if want == Want::SaveAll && COUNT.with_borrow(|(left, ..)| *left > 0) {
        return one_more(Err((what, why)));
    }
    toast::hide();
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
    let not_saved = |trouble: std::io::Error| gone_wrong("The file could not be saved", trouble.to_string(), want);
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
            if want != Want::Ready {
                toast::hide();
                opened(mail, n, path, want);
            }
        }
        Want::Save | Want::SaveAll => {
            let folder = downloads();
            let path = free(&folder, &name);
            if let Err(trouble) = std::fs::create_dir_all(&folder).and_then(|()| write(&path, bytes)) {
                return not_saved(trouble);
            }
            if want == Want::Save {
                return saved(vec![path]);
            }
            one_more(Ok(path));
        }
        Want::SaveAs => {
            toast::hide();
            let Some(mtm) = MainThreadMarker::new() else { return };
            let panel = NSSavePanel::savePanel(mtm);
            panel.setNameFieldStringValue(&NSString::from_str(&name));
            panel.setDirectoryURL(Some(&url(&downloads())));
            let (bytes, chosen) = (bytes.to_vec(), panel.clone());
            let done = RcBlock::new(move |button: NSModalResponse| {
                let path = chosen.URL().and_then(|url| url.path()).filter(|_| button == NSModalResponseOK);
                if let Some(Err(trouble)) = path.map(|path| write(Path::new(&path.to_string()), &bytes)) {
                    crate::say("The file could not be saved", &trouble.to_string(), None);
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

fn saved(paths: Vec<PathBuf>) {
    let words = if let [path] = &paths[..] { format!("Saved {}", path.file_name().unwrap_or_default().to_string_lossy()) } else { format!("Saved {} files", paths.len()) };
    let show = move || {
        let all: Vec<_> = paths.iter().map(|path| url(path)).collect();
        NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&all));
    };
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


