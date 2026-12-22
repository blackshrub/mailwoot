//! The files that hang on a mail: looking at them, opening them and keeping them. They are fetched from Gmail when somebody wants them.
use std::cell::RefCell;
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
    Look,
    Open,
    Save,
    SaveAs,
    /// All files of the mail, into the folder for downloads.
    SaveAll,
}

/// Fetches file `n` of a mail and does with it what the person wants. The files count as the cards do.
pub fn get(mail: u32, n: usize, want: Want) {
    toast::show("Fetching\u{2026}", None, 30.0);
    with_mails(|mails| mails.tell(Event::Whole(mail, Box::new(move |whole| {
        let files = whole.map(|whole| whole.files().into_iter().filter(|file| file.id.is_empty() && !file.name.is_empty() && !file.kind.eq_ignore_ascii_case("text/calendar")).collect::<Vec<_>>());
        DispatchQueue::main().exec_async(move || {
            let Some(files) = files else { return failed() };
            if want == Want::SaveAll {
                COUNT.set((files.len(), vec![]));
                files.into_iter().for_each(|file| bytes(mail, file, want));
            } else if let Some(file) = files.into_iter().nth(n) {
                bytes(mail, file, want);
            } else {
                failed();
            }
        });
    }))));
}

thread_local! {
    /// How many files are still to come, and the ones that were saved.
    static COUNT: RefCell<(usize, Vec<PathBuf>)> = const { RefCell::new((0, vec![])) };
    /// What the panel of Quick Look shows.
    static SHOWN: RefCell<Option<(PathBuf, Retained<Source>)>> = const { RefCell::new(None) };
}

fn failed() {
    toast::hide();
    crate::say("The file could not be fetched", "Gmail did not answer. Please try again when the Mac is online.", None);
}

fn bytes(mail: u32, file: Attached, want: Want) {
    if file.at.is_empty() {
        return here(mail, &file.name, &file.here, want);
    }
    let Attached { name, at, .. } = file;
    with_mails(|mails| mails.tell(Event::Bytes(mail, at, Box::new(move |bytes| DispatchQueue::main().exec_async(move || match bytes {
        Some(bytes) => here(mail, &name, &bytes, want),
        None => failed(),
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
    let mark = format!("0083;{:x};Pulse Mail;", engine::when::now());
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

fn here(mail: u32, name: &str, bytes: &[u8], want: Want) {
    let name = plain(name);
    let not_saved = |trouble: std::io::Error| {
        toast::hide();
        crate::say("The file could not be saved", &trouble.to_string(), None);
    };
    match want {
        Want::Look | Want::Open => {
            let folder = std::env::temp_dir().join(format!("pulse-mail/{mail}"));
            let path = folder.join(&name);
            if let Err(trouble) = std::fs::create_dir_all(&folder).and_then(|()| write(&path, bytes)) {
                return not_saved(trouble);
            }
            toast::hide();
            if want == Want::Look { look(path) } else { _ = NSWorkspace::sharedWorkspace().openURL(&url(&path)) }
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
            let done = COUNT.with_borrow_mut(|(left, saved)| {
                *left = left.saturating_sub(1);
                saved.push(path);
                (*left == 0).then(|| std::mem::take(saved))
            });
            done.into_iter().for_each(saved);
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

#[link(name = "Quartz", kind = "framework")]
unsafe extern "C" {}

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
            1
        }

        #[unsafe(method_id(previewPanel:previewItemAtIndex:))]
        fn item(&self, _panel: *mut AnyObject, _n: isize) -> Option<Retained<NSURL>> {
            SHOWN.with_borrow(|shown| shown.as_ref().map(|(path, _)| url(path)))
        }
    }
);

/// Opens the panel of Quick Look. It asks the view that has the keyboard who fills it, and that one calls `fill`.
fn look(path: PathBuf) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    // SAFETY: the usual way to make an object.
    let source: Retained<Source> = unsafe { msg_send![Source::alloc(mtm), init] };
    SHOWN.set(Some((path, source)));
    crate::reader::with_front(|reader| {
        if let Some(window) = reader.paper.window() {
            window.makeFirstResponder(Some(&reader.paper));
        }
    });
    // SAFETY: the types are the ones in Apple's documentation.
    unsafe {
        let panel: Option<Retained<AnyObject>> = msg_send![class!(QLPreviewPanel), sharedPreviewPanel];
        if let Some(panel) = panel {
            let () = msg_send![&panel, makeKeyAndOrderFront: None::<&AnyObject>];
            let () = msg_send![&panel, reloadData];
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
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("pulse-mail"));
}


