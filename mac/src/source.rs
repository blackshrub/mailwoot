//! A window with a mail as it went over the net, for whoever wants to see its headers.
use dispatch2::DispatchQueue;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSBackingStoreType, NSFont, NSScrollView, NSTextView, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSSize, NSString};

use crate::draw::rect;
use crate::{toast, with_mails};

pub fn open(mail: u32) {
    toast::show("Fetching\u{2026}", None, 900.0);
    with_mails(|mails| mails.tell(Event::Raw(mail, Box::new(move |raw| DispatchQueue::main().exec_async(move || {
        toast::hide();
        match raw {
            Some(raw) => show(&String::from_utf8_lossy(&raw)),
            None => crate::say("The original could not be fetched", "The mail service did not answer. Please try again when the Mac is online.", None),
        }
    })))));
}

fn show(text: &str) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let area = rect(0.0, 0.0, 820.0, 640.0);
    let how = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::Resizable;
    // SAFETY: the usual way to make a window. `keep_open` holds it until it is closed, so AppKit may not release it as well.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), area, how, NSBackingStoreType::Buffered, false);
        window.setReleasedWhenClosed(false);
        window
    };
    window.setTitle(&NSString::from_str("Original"));
    window.setMinSize(NSSize::new(420.0, 240.0));
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), area);
    scroll.setHasVerticalScroller(true);
    let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), area);
    view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    view.setEditable(false);
    view.setRichText(false);
    view.setUsesFindBar(true);
    view.setFont(NSFont::userFixedPitchFontOfSize(12.0).as_deref());
    view.setTextContainerInset(NSSize::new(12.0, 12.0));
    // Millions of letters of an attachment help nobody, and laying them out takes seconds.
    let shown: String = text.chars().take(400_000).collect();
    view.setString(&NSString::from_str(&shown));
    scroll.setDocumentView(Some(&view));
    window.setContentView(Some(&scroll));
    window.center();
    window.makeKeyAndOrderFront(None);
    keep_open(window);
}

/// Holds a window for as long as it is open.
pub fn keep_open(window: Retained<NSWindow>) {
    thread_local! {
        static OPEN: std::cell::RefCell<Vec<Retained<NSWindow>>> = const { std::cell::RefCell::new(vec![]) };
    }
    OPEN.with_borrow_mut(|all| {
        all.retain(|one| one.isVisible() || one.isMiniaturized());
        all.push(window);
    });
}
