//! The first window of a new person: one button that adds the first account, what to do while Google's page is open in the browser, and what
//! helps when that came to nothing. The window with the mail takes its place as soon as there is an account.
use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSButton, NSColor, NSControlSize, NSFont, NSImageView, NSProgressIndicator, NSProgressIndicatorStyle, NSTextAlignment, NSTextField,
    NSWindow, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::NSString;

use crate::draw::rect;
use crate::forms::{Form, Page};
use crate::touch::fade;
use crate::with_mails;

const WIDE: f64 = 480.0;
const HIGH: f64 = 420.0;

#[derive(Clone, PartialEq)]
enum Step {
    Start,
    /// The person is in the browser.
    Away,
    Trouble(String),
}

struct Welcome {
    window: Retained<NSWindow>,
    page: Retained<Page>,
}

thread_local! {
    static OPEN: RefCell<Option<Rc<Welcome>>> = const { RefCell::new(None) };
}

fn with(f: impl FnOnce(&Welcome)) {
    if let Some(welcome) = OPEN.with_borrow(Clone::clone) {
        f(&welcome);
    }
}

pub fn is_open() -> bool {
    OPEN.with_borrow(Option::is_some)
}

/// Shows the window, in front of everything else.
pub fn open() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if !is_open() {
        let how = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::FullSizeContentView;
        // SAFETY: the usual way to make a window. `OPEN` holds it, so AppKit may not release it as well.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), rect(0.0, 0.0, WIDE, HIGH), how, NSBackingStoreType::Buffered, false);
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(&NSString::from_str("Welcome to Mailwoot"));
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        window.setTitlebarAppearsTransparent(true);
        window.setMovableByWindowBackground(true);
        let page = Page::new(mtm, WIDE);
        page.setWantsLayer(true);
        window.setContentView(Some(&page));
        window.center();
        OPEN.set(Some(Rc::new(Welcome { window, page })));
        with(|welcome| welcome.show(&Step::Start));
    }
    with(|welcome| welcome.window.makeKeyAndOrderFront(None));
}

pub fn closed(window: &NSWindow) {
    if OPEN.with_borrow(|open| open.as_ref().is_some_and(|open| &*open.window == window)) {
        OPEN.take();
    }
}

/// Signing in came to nothing. Without a reason the person changed their mind.
pub fn ended(why: &str) {
    with(|welcome| welcome.show(&if why.is_empty() { Step::Start } else { Step::Trouble(why.into()) }));
}

/// There is an account now.
pub fn done() {
    if let Some(welcome) = OPEN.take() {
        welcome.window.orderOut(None);
    }
}

fn begin() {
    let mut answer = Ok(());
    with_mails(|mails| answer = mails.sign_in(None));
    with(|welcome| welcome.show(&match answer {
        Ok(()) => Step::Away,
        Err(why) => Step::Trouble(why),
    }));
}

impl Welcome {
    fn show(&self, step: &Step) {
        let (page, mtm) = (&self.page, self.page.mtm());
        page.clear();
        let form = Form::new(page);
        // Words of the system, so that VoiceOver, the dark theme and more contrast come with them.
        let words = |text: &str, font: &NSFont, color: &NSColor, y: f64, wide: f64, high: f64| {
            let label = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
            label.setFont(Some(font));
            label.setTextColor(Some(color));
            label.setAlignment(NSTextAlignment::Center);
            label.setSelectable(false);
            label.setFrame(rect((WIDE - wide) / 2.0, y, wide, high));
            page.addSubview(&label);
        };
        let button = |name: &str, y: f64, main: bool, then: fn()| {
            // SAFETY: the target is set below, and none is needed before that.
            let button = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(name), None, None, mtm) };
            button.setControlSize(NSControlSize::Large);
            if main {
                button.setKeyEquivalent(&NSString::from_str("\r"));
            }
            let wide = if main { 240.0 } else { 180.0 };
            button.setFrame(rect((WIDE - wide) / 2.0, y, wide, 36.0));
            form.listen_to(&button, move |_| then());
            page.addSubview(&button);
        };
        if let Some(icon) = NSApplication::sharedApplication(mtm).applicationIconImage() {
            let picture = NSImageView::imageViewWithImage(&icon, mtm);
            picture.setFrame(rect((WIDE - 112.0) / 2.0, 44.0, 112.0, 112.0));
            page.addSubview(&picture);
        }
        // SAFETY: a constant that AppKit has had since macOS 10.11.
        let title = NSFont::systemFontOfSize_weight(26.0, unsafe { objc2_app_kit::NSFontWeightBold });
        let (text, small) = (NSFont::systemFontOfSize(15.0), NSFont::systemFontOfSize(12.0));
        let (ink, grey) = (NSColor::labelColor(), NSColor::secondaryLabelColor());
        let head = |name: &str, about: &str| {
            words(name, &title, &ink, 170.0, 420.0, 34.0);
            words(about, &text, &grey, 210.0, 360.0, 60.0);
        };
        match step {
            Step::Start => {
                head("Welcome to Mailwoot", "All your Gmail accounts in one fast app.");
                button("Add Gmail Account", 258.0, true, begin);
                words(
                    "You sign in on Google's page in your browser, so Mailwoot never sees your password. Your mail is kept on this Mac.",
                    &small, &grey, 316.0, 340.0, 50.0,
                );
            }
            Step::Away => {
                head("Continue in Your Browser", "Sign in on Google's page. Your mail opens here as soon as you are done.");
                let wheel = NSProgressIndicator::new(mtm);
                wheel.setStyle(NSProgressIndicatorStyle::Spinning);
                wheel.setControlSize(NSControlSize::Small);
                wheel.setFrame(rect((WIDE - 16.0) / 2.0, 272.0, 16.0, 16.0));
                // SAFETY: the method takes any sender.
                unsafe { wheel.startAnimation(None) };
                page.addSubview(&wheel);
                button("Open the Page Again", 312.0, false, begin);
            }
            Step::Trouble(why) => {
                head("The Account Was Not Added", why);
                button("Try Again", 290.0, true, begin);
            }
        }
        fade(page);
    }
}
