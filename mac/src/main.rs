//! A mail window for the Mac in one native program.
mod draw;
mod header;
mod icons;
mod list;
mod measure;
mod mails;
mod page;
mod reader;
mod sidebar;

use std::cell::{Cell, OnceCell};
use std::path::PathBuf;
use std::time::Duration;

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, class, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSAutoresizingMaskOptions as Fit, NSBackingStoreType, NSColor, NSMenu,
    NSMenuItem, NSScreen, NSView, NSWindow, NSWindowButton, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSNotification, NSObject, NSObjectProtocol, NSPoint, NSSize, NSString};

use crate::draw::rect;
use crate::header::Header;
use crate::list::List;
use crate::mails::{Answer, Mails, Place, START, title};
use crate::reader::Reader;
use crate::sidebar::{Places, Shadow, Sidebar};

pub struct Window {
    pub window: Retained<NSWindow>,
    pub header: Retained<Header>,
    pub places: Retained<Places>,
    pub list: Retained<List>,
    pub reader: Reader,
    /// Where the person is, or was before they started to search.
    place: Cell<Place>,
}

impl Window {
    pub fn go(&self, place: Place) {
        self.place.set(place);
        self.header.write("");
        self.header.name(title(place));
        with_mails(|mails| mails.list(place, ""));
    }

    /// Shows what fits the text. Without a text the place from before comes back.
    pub fn search(&self, text: &str) {
        let place = self.place.get();
        if text.trim().is_empty() {
            self.header.name(title(place));
        } else {
            let named = text.split_once("in:").map(|(_, rest)| rest.trim_start().trim_start_matches('"'));
            let named = named.map_or("", |rest| rest.split(['"', ' ', ')']).next().unwrap_or_default());
            self.header.name(&format!("Searching {}", if named.is_empty() && place.account.is_none() { "All" } else { named }));
        }
        with_mails(|mails| mails.list(place, text.trim()));
    }

    /// The engine has something. Runs on the main thread soon after.
    pub fn take_answers(&self) {
        while self.take_answer(Duration::ZERO) {}
    }

    fn take_answer(&self, wait: Duration) -> bool {
        let mut answer = None;
        with_mails(|mails| answer = mails.answered(wait));
        match answer {
            Some(Answer::List(found)) => {
                let took = found.took;
                if !self.list.show(found) {
                    self.reader.close(self.list.mail(0));
                }
                measure::listed(took);
            }
            Some(Answer::Counts(counts)) => self.places.count(counts),
            None => return false,
        }
        true
    }
}

thread_local! {
    static MAILS: OnceCell<Mails> = const { OnceCell::new() };
    static WINDOW: OnceCell<Window> = const { OnceCell::new() };
}

pub fn with_mails(f: impl FnOnce(&Mails)) {
    MAILS.with(|m| {
        if let Some(m) = m.get() {
            f(m);
        }
    });
}

pub fn with_window(f: impl FnOnce(&Window)) {
    WINDOW.with(|w| {
        if let Some(w) = w.get() {
            f(w);
        }
    });
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailRoot"]
    struct Root;

    impl Root {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

define_class!(
    // SAFETY: NSObject has no conditions for subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailDelegate"]
    struct Delegate;

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the methods have the signatures that AppKit calls.
    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launched(&self, _note: &NSNotification) {
            let mtm = self.mtm();
            measure::mark("app siap");
            NSApplication::sharedApplication(mtm).activate();
            // Now that the app is active, the window can take the keyboard.
            with_window(|w| w.window.makeKeyAndOrderFront(None));
            // Answers that came before the window was there.
            with_window(Window::take_answers);
            measure::start(mtm);
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn quit_with_window(&self, _app: &NSApplication) -> bool {
            true
        }
    }
);

/// Puts the window on the screen. macOS takes a tenth of a second to get an app going, so this happens before that and not after it.
fn show(mtm: MainThreadMarker) {
    let window = build(mtm);
    measure::mark("jendela dibuat");
    window.header.name(title(START));
    // The first picture has mail in it: what was there last time, or on the very first start the real list.
    let mut kept = None;
    with_mails(|mails| kept = mails.first());
    if let Some((found, counts)) = kept {
        window.list.show(found);
        window.places.count(counts);
    } else {
        window.take_answer(Duration::from_millis(1500));
    }
    window.window.makeKeyAndOrderFront(None);
    window.window.makeFirstResponder(Some(&window.list));
    measure::mark("daftar terisi");
    window.window.displayIfNeeded();
    // SAFETY: the method takes nothing and gives nothing back.
    let () = unsafe { msg_send![class!(CATransaction), flush] };
    measure::mark("gambar terkirim");
    measure::proof(&window.window);
    WINDOW.with(|w| w.set(window).ok());
    DispatchQueue::main().exec_async(|| with_window(|w| w.reader.load()));
}

fn build(mtm: MainThreadMarker) -> Window {
    let area = NSScreen::mainScreen(mtm).map_or(rect(0.0, 0.0, 1440.0, 900.0), |s| s.visibleFrame());
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView;
    // SAFETY: the usual way to make a window. It is kept for as long as the program runs, so AppKit may not release it.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), area, style, NSBackingStoreType::Buffered, false);
        window.setReleasedWhenClosed(false);
        window
    };
    window.setTitlebarAppearsTransparent(true);
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window.setBackgroundColor(Some(&NSColor::whiteColor()));
    window.setMinSize(NSSize::new(1100.0, 500.0));

    let (wide, high) = (area.size.width, area.size.height);
    // SAFETY: the usual way to make a view.
    let root: Retained<Root> = unsafe { msg_send![Root::alloc(mtm), initWithFrame: rect(0.0, 0.0, wide, high)] };
    root.setWantsLayer(true);
    window.setContentView(Some(&root));

    let top = header::HEIGHT;
    let middle = sidebar::WIDTH + list::WIDTH;
    let add = |view: &NSView, fit: Fit| {
        view.setAutoresizingMask(fit);
        root.addSubview(view);
    };
    let (scroll, list) = List::new(mtm, rect(sidebar::WIDTH, top, list::WIDTH, high - top));
    add(&scroll, Fit::ViewHeightSizable);
    add(&header::Line::new(mtm, rect(middle, top, 1.0, high - top)), Fit::ViewHeightSizable);
    let reader = Reader::new(mtm, rect(middle + 1.0, top, wide - middle - 1.0, high - top));
    add(&reader.bar, Fit::ViewWidthSizable);
    let header = Header::new(mtm, rect(sidebar::WIDTH, 0.0, wide - sidebar::WIDTH, top));
    add(&header, Fit::ViewWidthSizable);
    let (sidebar, places) = Sidebar::new(mtm, rect(0.0, 0.0, sidebar::WIDTH, high));
    add(&sidebar, Fit::ViewHeightSizable);
    add(&Shadow::new(mtm, rect(sidebar::WIDTH, 0.0, 14.0, high)), Fit::ViewHeightSizable);

    let buttons = [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton];
    for (n, button) in buttons.into_iter().enumerate() {
        if let Some(button) = window.standardWindowButton(button) {
            button.setFrameOrigin(NSPoint::new(9.0 + 20.0 * n as f64, button.frame().origin.y));
        }
    }
    Window { window, header, places, list, reader, place: Cell::new(START) }
}

fn menu(app: &NSApplication, mtm: MainThreadMarker) {
    let bar = NSMenu::new(mtm);
    let app_menu: &[(&str, Sel, &str)] = &[("Close Window", sel!(performClose:), "w"), ("Quit Email", sel!(terminate:), "q")];
    // Without these entries the usual keys do nothing in the search field.
    let edit: &[(&str, Sel, &str)] = &[
        ("Undo", sel!(undo:), "z"), ("Redo", sel!(redo:), "Z"), ("Cut", sel!(cut:), "x"), ("Copy", sel!(copy:), "c"), ("Paste", sel!(paste:), "v"),
        ("Select All", sel!(selectAll:), "a"),
    ];
    for (name, entries) in [("Email", app_menu), ("Edit", edit)] {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(name));
        for (title, action, key) in entries {
            // SAFETY: every action exists on objects in the responder chain.
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(title), Some(*action), &NSString::from_str(key))
            };
            menu.addItem(&item);
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    }
    app.setMainMenu(Some(&bar));
}

/// What follows `name` on the command line.
pub fn option(name: &str) -> Option<String> {
    std::env::args().skip_while(|a| a != name).nth(1)
}

fn main() {
    // Trial only: fills a folder with invented mail and stops.
    if let Some(dir) = option("--contoh") {
        let count = option("--jumlah").and_then(|n| n.parse().ok()).unwrap_or(230_000);
        sample::fill(dir.as_ref(), count, engine::when::now()).expect("the folder can be filled");
        // One look at it, so that the trial starts as it would on any other day.
        let mails = Mails::open(dir.into(), START).expect("the new folder can be opened");
        while !matches!(mails.answered(Duration::from_secs(60)), Some(Answer::Counts(_)) | None) {}
        return;
    }
    let dir = option("--data").map_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support/local.email.trial"), PathBuf::from);
    measure::mark("program");
    let mails = Mails::open(dir, START).expect("the mail on this Mac can be opened");
    measure::mark("email dibuka");
    MAILS.with(|m| m.set(mails).ok());

    let mtm = MainThreadMarker::new().expect("main runs on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    menu(&app, mtm);
    // SAFETY: the usual way to make an object.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(mtm), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    show(mtm);
    app.run();
}
