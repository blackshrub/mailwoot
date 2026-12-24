//! Reads the words of files that need macOS: PDF with PDFKit, photos and scanned pages with Vision, and old Word documents with AppKit. All of it runs
//! on this Mac, in a process of its own that ends after one file (`engine::inside::read_apart`), so the app never loads these frameworks.
use engine::inside::{Kind, MOST_TEXT};
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{AnyThread, msg_send};
use objc2_app_kit::{NSAttributedStringDocumentFormats, NSDocFormatTextDocumentType, NSDocumentTypeDocumentOption, NSImage};
use objc2_core_foundation::CFData;
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSArray, NSAttributedString, NSData, NSDictionary, NSError, NSSize, NSString};
use objc2_image_io::CGImageSource;
use std::ffi::CStr;
use std::ptr::null_mut;

/// So many dots has the longer side of a picture whose words are looked for. A receipt or a page of a book is sharp enough with these.
const SIDE: i64 = 3000;
/// So many pages of a scanned document are looked at. Each takes a good part of a second.
const SCANNED: usize = 20;

/// Has a process of its own read the file, and hands on what it says.
pub fn read_later(bytes: Vec<u8>, kind: Kind, give: Box<dyn FnOnce(Option<String>) + Send>) {
    let work = move || give(std::env::current_exe().ok().and_then(|program| engine::inside::read_apart(&program, &bytes, kind)));
    let _ = std::thread::Builder::new().name("words of a file".into()).stack_size(256 << 10).spawn(work);
}

pub fn read(bytes: &[u8], kind: Kind) -> Option<String> {
    autoreleasepool(|_| match kind {
        Kind::Pdf => pdf(bytes),
        Kind::Photo => {
            // SAFETY: the data lives as long as the source.
            let source = unsafe { CGImageSource::with_data(&CFData::from_bytes(bytes), None) }?;
            seen(&*crate::pictures::small(&source, 0, SIDE)?)
        }
        Kind::Old => old(bytes),
        _ => None,
    })
}

fn class(library: &str, name: &CStr) -> Option<&'static AnyClass> {
    crate::library(library);
    AnyClass::get(name)
}

fn pdf(bytes: &[u8]) -> Option<String> {
    // It stands alone since macOS 11 or so, and was a part of Quartz before.
    let document = class("PDFKit", c"PDFDocument").or_else(|| class("Quartz", c"PDFDocument"))?;
    let mut text = String::new();
    // SAFETY: the methods and their types are those of Apple's headers.
    unsafe {
        let empty: Allocated<AnyObject> = msg_send![document, alloc];
        let document: Option<Retained<AnyObject>> = msg_send![empty, initWithData: &*NSData::with_bytes(bytes)];
        let document = document?;
        // The person has the password, and Mailwoot does not.
        let locked: Bool = msg_send![&document, isLocked];
        if locked.as_bool() {
            return None;
        }
        let (pages, mut scanned): (usize, usize) = (msg_send![&document, pageCount], 0);
        for n in 0..pages {
            if text.len() > MOST_TEXT {
                break;
            }
            autoreleasepool(|_| {
                let page: Option<Retained<AnyObject>> = msg_send![&document, pageAtIndex: n];
                let Some(page) = page else { return };
                let words: Option<Retained<NSString>> = msg_send![&page, string];
                let words = words.map(|words| words.to_string()).unwrap_or_default();
                // A page that is only a picture has no letters, or no more than a number that a scanner put on it.
                let words = if words.chars().filter(|c| c.is_alphanumeric()).count() < 16 && scanned < SCANNED {
                    scanned += 1;
                    format!("{words}\n{}", picture(&page).and_then(|picture| seen(&picture)).unwrap_or_default())
                } else {
                    words
                };
                text.push_str(&words);
                text.push('\n');
            });
        }
    }
    (!text.trim().is_empty()).then_some(text)
}

/// A page as a picture.
fn picture(page: &AnyObject) -> Option<Retained<CGImage>> {
    // SAFETY: the methods and their types are those of Apple's headers. 1 is the box that people see, `kPDFDisplayBoxCropBox`.
    unsafe {
        let side = SIDE as f64;
        let image: Option<Retained<NSImage>> = msg_send![page, thumbnailOfSize: NSSize::new(side, side), forBox: 1_isize];
        let image = image?;
        image.CGImageForProposedRect_context_hints(null_mut(), None, None)
    }
}

/// The words that Vision sees on a picture, one line of it on each line.
fn seen(picture: &CGImage) -> Option<String> {
    let (ask, look) = (class("Vision", c"VNRecognizeTextRequest")?, class("Vision", c"VNImageRequestHandler")?);
    // SAFETY: the methods and their types are those of Apple's headers.
    unsafe {
        let ask: Retained<AnyObject> = msg_send![ask, new];
        // The slower and better way, `VNRequestTextRecognitionLevelAccurate`.
        let () = msg_send![&ask, setRecognitionLevel: 0_isize];
        let () = msg_send![&ask, setAutomaticallyDetectsLanguage: Bool::YES];
        let empty: Allocated<AnyObject> = msg_send![look, alloc];
        let look: Retained<AnyObject> = msg_send![empty, initWithCGImage: picture, options: &*NSDictionary::<NSString, AnyObject>::new()];
        let done: Bool = msg_send![&look, performRequests: &*NSArray::from_slice(&[&*ask]), error: null_mut::<*mut NSError>()];
        if !done.as_bool() {
            return None;
        }
        let lines: Option<Retained<NSArray<AnyObject>>> = msg_send![&ask, results];
        let lines: Vec<String> = lines?.to_vec().into_iter().filter_map(|line| {
            let best: Retained<NSArray<AnyObject>> = msg_send![&line, topCandidates: 1_usize];
            let words: Retained<NSString> = msg_send![&best.firstObject()?, string];
            Some(words.to_string())
        }).collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }
}

fn old(bytes: &[u8]) -> Option<String> {
    // SAFETY: the constants are always there, and the option goes with the type that it asks for.
    unsafe {
        let how = NSDictionary::from_slices(&[NSDocumentTypeDocumentOption], &[&**NSDocFormatTextDocumentType as &AnyObject]);
        let text = NSAttributedString::initWithData_options_documentAttributes_error(NSAttributedString::alloc(), &NSData::with_bytes(bytes), &how, None).ok()?;
        let text = text.string().to_string();
        (!text.trim().is_empty()).then_some(text)
    }
}
