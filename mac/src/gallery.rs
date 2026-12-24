//! Measuring only: `--pages <folder of mails> <folder for the results>` lays every mail out and draws it, once with our engine and once with
//! WebKit, without a window on the screen. The pictures are compared on the server with `race/compare.py`.
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::Instant;

use block2::RcBlock;
use engine::imap::wire;
use engine::page::scene::Scene;
use engine::page::text::Fonts;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSApplication, NSImage};
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo};
use objc2_foundation::{
    NSData, NSDictionary, NSError, NSMutableURLRequest, NSNumber, NSObject, NSObjectProtocol, NSString, NSURL, NSURLResponse, NSURLSession, NSURLSessionConfiguration,
};
use objc2_web_kit::{WKNavigation, WKNavigationDelegate, WKSnapshotConfiguration, WKWebView, WKWebViewConfiguration};

use crate::draw::{Pen, rect, themed};
use crate::letters::Letters;
use crate::pages::Page;
use crate::paper::BASE;
use crate::pictures::Pictures;
use crate::scenes;

const WIDE: f64 = 700.0;
const HIGHEST: f64 = 8000.0;

struct State {
    web: Retained<WKWebView>,
    mails: Vec<(String, String)>,
    at: Cell<usize>,
    since: Cell<Instant>,
    out: PathBuf,
    lines: RefCell<Vec<String>>,
}

define_class!(
    // SAFETY: NSObject has no conditions for subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailGallery"]
    #[ivars = State]
    struct Gallery;

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Gallery {}

    // SAFETY: the method has the signature that WebKit calls.
    unsafe impl WKNavigationDelegate for Gallery {
        #[unsafe(method(webView:didFinishNavigation:))]
        fn loaded(&self, web: &WKWebView, _going: Option<&WKNavigation>) {
            let loaded = self.ivars().since.get().elapsed().as_secs_f64() * 1e3;
            let this = objc2::Message::retain(self);
            let sized = RcBlock::new(move |high: *mut objc2::runtime::AnyObject, _: *mut NSError| {
                // SAFETY: WebKit hands over a valid object or nothing.
                let high = unsafe { high.as_ref() }.and_then(|high| high.downcast_ref::<NSNumber>()).map_or(1.0, |high| high.as_f64());
                this.shoot(loaded, high);
            });
            // SAFETY: the script is ours.
            unsafe { web.evaluateJavaScript_completionHandler(&NSString::from_str("Math.max(document.documentElement.offsetHeight, document.body.scrollHeight)"), Some(&sized)) };
        }
    }
);

impl Gallery {
    fn shoot(&self, loaded: f64, high: f64) {
        let state = self.ivars();
        let web = &state.web;
        web.setFrame(rect(0.0, 0.0, WIDE, high.clamp(1.0, HIGHEST)));
        let this = objc2::Message::retain(self);
        let done = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
            let state = this.ivars();
            let name = &state.mails[state.at.get()].0;
            // SAFETY: WebKit hands over a valid image or nothing.
            if let Some(tiff) = unsafe { image.as_ref() }.and_then(NSImage::TIFFRepresentation)
                && let Some(bitmap) = NSBitmapImageRep::imageRepWithData(&tiff)
            {
                save(&bitmap, &state.out.join("g-web").join(format!("{name}.png")));
            }
            state.lines.borrow_mut().push(format!("web {name} {loaded:.3} 0 {high:.0}"));
            state.at.set(state.at.get() + 1);
            this.next();
        });
        // SAFETY: plain calls with valid objects.
        unsafe {
            let how = WKSnapshotConfiguration::new(self.mtm());
            how.setAfterScreenUpdates(true);
            web.takeSnapshotWithConfiguration_completionHandler(Some(&how), &done);
        }
    }

    fn next(&self) {
        let state = self.ivars();
        let Some((_, html)) = state.mails.get(state.at.get()) else {
            let _ = std::fs::write(state.out.join("pages.txt"), state.lines.borrow().join("\n") + "\n");
            std::process::exit(0);
        };
        state.web.setFrame(rect(0.0, 0.0, WIDE, 900.0));
        state.since.set(Instant::now());
        // SAFETY: no address belongs to the text.
        unsafe { state.web.loadHTMLString_baseURL(&NSString::from_str(html), None) };
    }
}

fn save(bitmap: &NSBitmapImageRep, path: &std::path::Path) {
    // SAFETY: no properties are given.
    if let Some(png) = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) } {
        std::fs::write(path, png.to_vec()).unwrap_or_else(|e| eprintln!("{}: {e}", path.display()));
    }
}

/// Draws a page twice as sharp, as on the screen of a Mac. Gives the picture and the milliseconds for the first `high` points.
fn draw(page: &Page, pictures: &Pictures, mail: u32, high: f64) -> Option<(CFRetained<CGImage>, f64)> {
    let space = CGColorSpace::new_device_rgb()?;
    // SAFETY: Core Graphics makes the memory itself.
    let to = unsafe { CGBitmapContextCreate(std::ptr::null_mut(), WIDE as usize * 2, high as usize * 2, 8, 0, Some(&space), CGImageAlphaInfo::PremultipliedFirst.0 | 2 << 12) }?;
    CGContext::translate_ctm(Some(&to), 0.0, high * 2.0);
    CGContext::scale_ctm(Some(&to), 2.0, -2.0);
    let pen = Pen::on(to.clone());
    let start = Instant::now();
    let area = rect(0.0, 0.0, WIDE, high);
    themed(|t| pen.fill(area, &t.white));
    scenes::draw_with(&pen, page, &scenes::Look::new(page, pictures, mail), (0.0, 0.0), area, None, &[]);
    let took = start.elapsed().as_secs_f64() * 1e3;
    CGBitmapContextCreateImage(Some(&to)).map(|image| (image, took))
}

/// The first call to Gmail after a start, with and without HTTP/3 taken for granted. No account is involved, and the answer is an error page.
fn first_calls() -> Vec<String> {
    let url = NSURL::URLWithString(&NSString::from_str("https://gmail.googleapis.com/")).expect("a valid address");
    (0..12).map(|n| {
        let asked = NSMutableURLRequest::requestWithURL(&url);
        asked.setAssumesHTTP3Capable(n % 2 == 1);
        let (tell, told) = std::sync::mpsc::channel();
        let done = RcBlock::new(move |_: *mut NSData, response: *mut NSURLResponse, _: *mut NSError| { let _ = tell.send(!response.is_null()); });
        let start = Instant::now();
        // SAFETY: the block takes what the system hands over, and the sender may be used on any thread.
        unsafe { NSURLSession::sessionWithConfiguration(&NSURLSessionConfiguration::ephemeralSessionConfiguration()).dataTaskWithRequest_completionHandler(&asked, &done) }.resume();
        let came = told.recv_timeout(std::time::Duration::from_secs(4)).unwrap_or(false);
        format!("call {} {:.1} {came}", if n % 2 == 1 { "h3" } else { "plain" }, start.elapsed().as_secs_f64() * 1e3)
    }).collect()
}

/// Whether macOS lets the right mail servers in and a wrong one not. Nobody signs in.
fn doors() -> Vec<String> {
    let config = wire::config(Box::new(crate::net::trusts));
    [("imap.mail.me.com", "imap.mail.me.com", true), ("outlook.office365.com", "outlook.office365.com", true), ("imap.fastmail.com", "imap.fastmail.com", true), ("imap.fastmail.com", "imap.mail.me.com", false)].into_iter().map(|(to, name, good)| {
        let start = Instant::now();
        let told = wire::Wire::open(to, 993).and_then(|mut wire| {
            wire.secure(name, &config)?;
            wire.line()
        });
        format!("door {to} as {name} {} {:.1} {}", told.is_ok() == good, start.elapsed().as_secs_f64() * 1e3, told.map_or_else(|why| why.to_string(), |hello| String::from_utf8_lossy(&hello).chars().take(60).collect()))
    }).collect()
}

pub fn run(mtm: MainThreadMarker, from: PathBuf, out: PathBuf) -> ! {
    crate::library("WebKit");
    for name in ["g-ours", "g-web"] {
        std::fs::create_dir_all(out.join(name)).expect("the folder for the results can be made");
    }
    let mut files: Vec<_> = std::fs::read_dir(&from).expect("the folder of mails is there").filter_map(|file| Some(file.ok()?.path())).filter(|file| file.extension().is_some_and(|kind| kind == "html")).collect();
    files.sort();
    let mails: Vec<(String, String)> = files.iter().map(|file| {
        let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        (name, format!("<!doctype html>{BASE}{}", String::from_utf8_lossy(&std::fs::read(file).unwrap_or_default())))
    }).collect();
    let mut lines = vec![];
    let start = Instant::now();
    let mut fonts = Fonts::new(Box::new(Letters::default()));
    fonts.dots = 2.0;
    lines.push(format!("fonts ready {:.3}", start.elapsed().as_secs_f64() * 1e3));
    lines.extend(first_calls());
    lines.extend(doors());
    let pictures = Pictures::new(out.clone());
    for (mail, (name, html)) in mails.iter().enumerate() {
        let mail = mail as u32;
        let ms = |since: Instant| since.elapsed().as_secs_f64() * 1e3;
        let start = Instant::now();
        let first = Scene::new(html, WIDE as f32, &mut fonts, &Default::default());
        let cold = ms(start);
        pictures.now(mail, &first.pictures);
        let sizes = pictures.sizes(mail, &first.pictures);
        let mut warm: Vec<f64> = (0..5).map(|_| { let start = Instant::now(); let _ = Scene::new(html, WIDE as f32, &mut fonts, &sizes); ms(start) }).collect();
        warm.sort_by(f64::total_cmp);
        let page = Page::new(Scene::new(html, WIDE as f32, &mut fonts, &sizes));
        // As the pane does it: only what is on the screen, the first time with the lines still to be made.
        let first_draw = draw(&page, &pictures, mail, 900.0).map_or(0.0, |drawn| drawn.1);
        let again = draw(&page, &pictures, mail, 900.0).map_or(0.0, |drawn| drawn.1);
        let high = f64::from(page.scene.height).clamp(1.0, HIGHEST).ceil();
        if let Some((image, _)) = draw(&page, &pictures, mail, high) {
            save(&NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image), &out.join("g-ours").join(format!("{name}.png")));
        }
        lines.push(format!("ours {name} {cold:.3} {:.3} {first_draw:.3} {again:.3} {high:.0}{}", warm[2], if page.scene.unsure { " unsure" } else { "" }));
    }
    // SAFETY: plain set-up calls on the main thread.
    let gallery: Retained<Gallery> = unsafe {
        let web = WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), rect(0.0, 0.0, WIDE, 900.0), &WKWebViewConfiguration::new(mtm));
        let state = State { web, mails, at: Cell::new(0), since: Cell::new(Instant::now()), out, lines: RefCell::new(lines) };
        msg_send![super(Gallery::alloc(mtm).set_ivars(state)), init]
    };
    // SAFETY: the gallery lives until the program ends.
    unsafe { gallery.ivars().web.setNavigationDelegate(Some(ProtocolObject::from_ref(&*gallery))) };
    gallery.next();
    NSApplication::sharedApplication(mtm).run();
    std::process::exit(1)
}
