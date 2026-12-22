//! The list of conversations. Only the rows near the screen exist. Each is one layer that is drawn once and then only moved, so scrolling
//! costs almost nothing however long the list is.
use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSEvent, NSScrollElasticity, NSScrollView, NSScrollerStyle, NSView, NSViewBoundsDidChangeNotification,
    NSViewFrameDidChangeNotification, NSViewLayerContentsRedrawPolicy,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObjectProtocol, NSPoint, NSRect};

use crate::draw::{Pen, rect, themed};
use crate::places::{Places, ROW};
use crate::sample::{self, CONVERSATIONS, Kind};

pub const WIDTH: f64 = 542.0;
/// Rows kept ready above and below the part that is visible.
const AHEAD: f64 = 260.0;

pub struct RowState {
    conversation: Cell<usize>,
    selected: Cell<bool>,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailRow"]
    #[ivars = RowState]
    pub struct Row;

    impl Row {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(isOpaque))]
        fn is_opaque(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            if let Some(pen) = Pen::current() {
                draw_row(&pen, self.ivars().conversation.get(), self.ivars().selected.get(), self.frame().size.height);
            }
        }
    }
);

impl Row {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RowState { conversation: Cell::new(usize::MAX), selected: Cell::new(false) });
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, WIDTH, ROW)] };
        this.setWantsLayer(true);
        this.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::OnSetNeedsDisplay);
        this
    }
}

fn draw_row(pen: &Pen, n: usize, selected: bool, height: f64) {
    let mail = sample::mail(n);
    themed(|t| {
        pen.fill(rect(0.0, 0.0, WIDTH, height), if selected { &t.selected } else { &t.white });
        let disc = rect(14.0, 12.0, 38.0, 38.0);
        pen.gradient(disc, mail.disc.0, (mail.disc.1, 1.0), true, false, 1.0);
        let initial = &mail.from[..1];
        pen.text(&t.initial, &t.white, initial, 33.0 - t.initial.width(initial) / 2.0, 12.0, 38.0, 38.0);

        pen.round(rect(530.0, 10.0, 4.0, 24.0), 2.0, &crate::draw::rgb(mail.color));
        let time = pen.text_right(&t.time, &t.grey, &mail.time, 523.0, 14.0, 14.0);
        let head = if mail.unread { &t.strong } else { &t.plain };
        let mut x = 66.0;
        if mail.unread {
            pen.disc(rect(67.0, 17.0, 10.0, 10.0), &t.accent);
            x = 85.0;
        }
        let count = if mail.count > 1 { format!("({})", mail.count) } else { String::new() };
        let room = 523.0 - time - 12.0 - x - if mail.count > 1 { t.plain.width(&count) + 4.0 } else { 0.0 };
        x += pen.text(head, &t.text, mail.from, x, 12.0, 18.0, room);
        pen.text(&t.plain, &t.text, &count, x + 4.0, 12.0, 18.0, 60.0);

        let clip = !mail.files.is_empty();
        pen.text(head, &t.text, mail.subject, 66.0, 37.0, 18.0, if clip { 436.0 } else { 469.0 });
        if clip {
            pen.icon(&t.icons.clip, 512.0, 37.0, 18.0, &t.light);
        }
        pen.paragraph(&t.preview, &t.grey, mail.preview, 66.0, 61.0, 18.0, 469.0, 3);

        let mut x = 66.0;
        for (kind, name) in mail.files {
            let wide = t.preview.width(name).min(150.0) + 50.0;
            pen.border(rect(x, 121.0, wide, 32.0), 8.0, &t.line);
            let icon = match kind {
                Kind::Pdf => &t.icons.pdf,
                Kind::Doc => &t.icons.doc,
                Kind::Sheet => &t.icons.sheet,
                Kind::Picture => &t.icons.picture,
                Kind::Other => &t.icons.other,
            };
            pen.icon(icon, x + 11.0, 128.0, 18.0, &t.light);
            pen.text(&t.preview, &t.file, name, x + 39.0, 128.0, 18.0, 150.0);
            x += wide + 13.0;
        }
    });
}

pub struct ListState {
    places: Places,
    rows: RefCell<Vec<Retained<Row>>>,
    selected: Cell<usize>,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailList"]
    #[ivars = ListState]
    pub struct List;

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for List {}

    impl List {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        /// AppKit asks for more than the visible part when it has time, so that fast scrolling finds rows ready.
        #[unsafe(method(prepareContentInRect:))]
        fn prepare_content(&self, _area: NSRect) {
            let ready = self.lay_out();
            // SAFETY: the method of the superclass takes the same rectangle.
            unsafe { msg_send![super(self), prepareContentInRect: ready] }
        }

        #[unsafe(method(scrolled:))]
        fn scrolled(&self, _note: &NSNotification) {
            self.lay_out();
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(self));
            }
            self.choose(self.ivars().places.at(at.y));
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            match event.keyCode() {
                125 => self.step(1),
                126 => self.step(-1),
                // SAFETY: hands a key we do not use to the superclass.
                _ => unsafe { msg_send![super(self), keyDown: event] },
            }
        }
    }
);

impl List {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> (Retained<NSScrollView>, Retained<Self>) {
        let places = Places::new();
        let height = places.top(CONVERSATIONS);
        let this = Self::alloc(mtm).set_ivars(ListState { places, rows: RefCell::default(), selected: Cell::new(usize::MAX) });
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, WIDTH, height)] };
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setHasVerticalScroller(true);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setVerticalScrollElasticity(NSScrollElasticity::Allowed);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&this));
        let clip = scroll.contentView();
        clip.setPostsBoundsChangedNotifications(true);
        clip.setPostsFrameChangedNotifications(true);
        let object: &AnyObject = &clip;
        // SAFETY: `scrolled:` exists above and takes a notification. The list lives as long as the program.
        unsafe {
            for change in [NSViewBoundsDidChangeNotification, NSViewFrameDidChangeNotification] {
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&this, sel!(scrolled:), Some(change), Some(object));
            }
        }
        (scroll, this)
    }

    /// Gives every place near the screen a row and returns the part that is ready.
    pub fn lay_out(&self) -> NSRect {
        let state = self.ivars();
        let seen = self.visibleRect();
        let first = state.places.at((seen.origin.y - AHEAD).max(0.0));
        let last = state.places.at(seen.origin.y + seen.size.height + AHEAD);
        let mut rows = state.rows.borrow_mut();
        let (mut missing, mut free) = ((first..=last).collect::<Vec<_>>(), Vec::new());
        for (slot, row) in rows.iter().enumerate() {
            let n = row.ivars().conversation.get();
            if (first..=last).contains(&n) { missing.retain(|&m| m != n) } else { free.push(slot) }
        }
        for n in missing {
            let slot = free.pop().unwrap_or_else(|| {
                let row = Row::new(self.mtm());
                self.addSubview(&row);
                rows.push(row);
                rows.len() - 1
            });
            let top = state.places.top(n);
            rows[slot].ivars().conversation.set(n);
            rows[slot].ivars().selected.set(state.selected.get() == n);
            rows[slot].setFrame(rect(0.0, top, WIDTH, state.places.top(n + 1) - top));
            rows[slot].setNeedsDisplay(true);
        }
        let top = state.places.top(first);
        rect(0.0, top, WIDTH, state.places.top(last + 1) - top)
    }

    pub fn choose(&self, n: usize) {
        let before = self.ivars().selected.replace(n);
        for row in self.ivars().rows.borrow().iter() {
            let state = row.ivars();
            if state.conversation.get() == n || state.conversation.get() == before {
                state.selected.set(state.conversation.get() == n);
                row.setNeedsDisplay(true);
            }
        }
        crate::with_window(|w| w.reader.open(n));
    }

    pub fn step(&self, by: isize) {
        let now = self.ivars().selected.get();
        let next = if now == usize::MAX { 0 } else { now.saturating_add_signed(by).min(CONVERSATIONS - 1) };
        let places = &self.ivars().places;
        self.scrollRectToVisible(rect(0.0, places.top(next), WIDTH, places.top(next + 1) - places.top(next)));
        self.choose(next);
    }

    pub fn show_from(&self, n: usize) {
        self.scroll_to(self.ivars().places.top(n));
    }

    pub fn scroll_to(&self, y: f64) {
        self.scrollPoint(NSPoint::new(0.0, y));
    }

    pub fn rows(&self) -> usize {
        self.ivars().rows.borrow().len()
    }
}
