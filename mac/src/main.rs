//! A mail window for the Mac in one native program.
mod draw;
mod header;
mod icons;
mod list;
mod measure;
mod page;
mod places;
mod reader;
mod sample;
mod sidebar;

use std::cell::OnceCell;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSAutoresizingMaskOptions as Fit, NSBackingStoreType, NSColor, NSMenu,
    NSMenuItem, NSScreen, NSView, NSWindow, NSWindowButton, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSNotification, NSObject, NSObjectProtocol, NSPoint, NSSize, NSString};

use crate::draw::rect;
use crate::header::Header;
use crate::list::List;
use crate::reader::Reader;
use crate::sidebar::{Shadow, Sidebar};

pub struct Window {
    pub window: Retained<NSWindow>,
    pub list: Retained<List>,
    pub reader: Reader,
}

thread_local! {
    static WINDOW: OnceCell<Window> = const { OnceCell::new() };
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
            let window = build(mtm);
            window.list.lay_out();
            window.window.makeKeyAndOrderFront(None);
            window.window.makeFirstResponder(Some(&window.list));
            NSApplication::sharedApplication(mtm).activate();
            WINDOW.with(|w| w.set(window).ok());
            measure::start(mtm);
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn quit_with_window(&self, _app: &NSApplication) -> bool {
            true
        }
    }
);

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
    add(&reader.web, Fit::ViewWidthSizable | Fit::ViewHeightSizable);
    add(&Header::new(mtm, rect(sidebar::WIDTH, 0.0, wide - sidebar::WIDTH, top)), Fit::ViewWidthSizable);
    add(&Sidebar::new(mtm, rect(0.0, 0.0, sidebar::WIDTH, high)), Fit::ViewHeightSizable);
    add(&Shadow::new(mtm, rect(sidebar::WIDTH, 0.0, 14.0, high)), Fit::ViewHeightSizable);

    let buttons = [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton];
    for (n, button) in buttons.into_iter().enumerate() {
        if let Some(button) = window.standardWindowButton(button) {
            button.setFrameOrigin(NSPoint::new(9.0 + 20.0 * n as f64, button.frame().origin.y));
        }
    }
    Window { window, list, reader }
}

fn menu(app: &NSApplication, mtm: MainThreadMarker) {
    let bar = NSMenu::new(mtm);
    let holder = NSMenuItem::new(mtm);
    let menu = NSMenu::new(mtm);
    for (title, action, key) in [("Close Window", sel!(performClose:), "w"), ("Quit Email", sel!(terminate:), "q")] {
        // SAFETY: both actions exist on objects in the responder chain.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(title), Some(action), &NSString::from_str(key))
        };
        menu.addItem(&item);
    }
    holder.setSubmenu(Some(&menu));
    bar.addItem(&holder);
    app.setMainMenu(Some(&bar));
}

fn main() {
    let mtm = MainThreadMarker::new().expect("main runs on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    menu(&app, mtm);
    // SAFETY: the usual way to make an object.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(mtm), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
}
