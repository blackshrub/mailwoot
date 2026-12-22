//! The list of conversations. Only the rows near the screen exist. Each is one layer that is drawn once and then only moved, so scrolling
//! costs almost nothing however long the list is.
use std::cell::{Cell, RefCell};

use engine::heights::ROW;
use engine::index::place_of;
use engine::line::Line;
use engine::when;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSEvent, NSScrollElasticity, NSScrollView, NSScrollerStyle, NSView, NSViewBoundsDidChangeNotification,
    NSViewFrameDidChangeNotification, NSViewLayerContentsRedrawPolicy,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObjectProtocol, NSPoint, NSRect, NSSize};

use crate::draw::{Pen, rect, themed};
use crate::mails::Found;

pub const WIDTH: f64 = 542.0;
/// Rows kept ready above and below the part that is visible.
const AHEAD: f64 = 260.0;

pub struct RowState {
    /// Its place in the list, and what it shows.
    n: Cell<usize>,
    line: RefCell<Line>,
    /// The colour of its account, where mail of several accounts is together.
    bar: Cell<Option<u32>>,
    marks: RefCell<Vec<String>>,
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
            let state = self.ivars();
            if let Some(mut pen) = Pen::current() {
                draw_row(&mut pen, state, self.frame().size.height);
            }
        }
    }
);

impl Row {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RowState { n: Cell::new(usize::MAX), line: RefCell::default(), bar: Cell::new(None), marks: RefCell::default(), selected: Cell::new(false) });
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, WIDTH, ROW)] };
        this.setWantsLayer(true);
        this.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::OnSetNeedsDisplay);
        this
    }
}

fn draw_row(pen: &mut Pen, state: &RowState, height: f64) {
    let (mail, selected) = (&*state.line.borrow(), state.selected.get());
    themed(|t| {
        pen.fill(rect(0.0, 0.0, WIDTH, height), if selected { &t.selected } else { &t.white });
        let disc = rect(15.0, 13.0, 36.0, 36.0);
        pen.gradient(disc, mail.colors.0, (mail.colors.1, 1.0), true, false, 1.0);
        pen.text(&t.initial, &t.white, &mail.letter, 33.0 - t.initial.width(&mail.letter) / 2.0, 12.0, 38.0, 38.0);

        if let Some(color) = state.bar.get() {
            pen.round(rect(530.0, 10.0, 4.0, 24.0), 2.0, &crate::draw::rgb(color));
        }
        let mut right = 523.0;
        if mail.pinned {
            right -= 26.0;
            pen.icon(&t.icons.pin, right, 12.0, 16.0, &t.accent);
        }
        right -= pen.text_right(&t.time, &t.grey, &when::in_list(mail.date, when::now()), right, 13.0, 14.0) + 12.0;
        let head = if mail.unread { &t.strong } else { &t.plain };
        let mut x = 66.0;
        if mail.unread || mail.flagged {
            pen.disc(rect(67.0, 17.0, 10.0, 10.0), if mail.flagged { &t.flagged } else { &t.accent });
            x = 85.0;
        }
        for (text, font) in [(mail.count.as_str(), &t.plain), (if mail.draft { "Draft" } else { "" }, &t.preview)] {
            right -= if text.is_empty() { 0.0 } else { font.width(text) + 4.0 };
        }
        x += pen.text(head, &t.text, &mail.names, x, 11.5, 18.0, right - x);
        if !mail.count.is_empty() {
            x += 4.0 + pen.text(&t.plain, &t.text, &mail.count, x + 4.0, 11.5, 18.0, 60.0);
        }
        if mail.draft {
            pen.text(&t.preview, &t.draft, "Draft", x + 4.0, 11.5, 18.0, 60.0);
        }

        let clip = !mail.files.is_empty();
        pen.1.clone_from(&state.marks.borrow());
        pen.text(head, &t.text, &mail.subject, 66.0, 36.5, 18.0, if clip { 436.0 } else { 469.0 });
        if clip {
            pen.icon(&t.icons.clip, 512.0, 37.0, 18.0, &t.light);
        }
        pen.paragraph(&t.preview, &t.grey, &mail.preview, 66.0, 59.5, 18.0, 469.0, 3);
        pen.1.clear();

        let mut x = 66.0;
        for (name, kind) in &mail.files {
            let wide = t.preview.width(name) + 50.0;
            pen.border(rect(x, 121.0, wide, 32.0), 8.0, &t.line);
            let icon = match kind.as_str() {
                "pdf" => &t.icons.pdf,
                "doc" | "docx" => &t.icons.doc,
                "xls" | "xlsx" => &t.icons.sheet,
                "jpg" | "jpeg" | "png" | "gif" => &t.icons.picture,
                _ => &t.icons.other,
            };
            pen.icon(icon, x + 11.0, 128.0, 18.0, &t.light);
            pen.text(&t.preview, &t.file, name, x + 39.0, 128.0, 18.0, 150.0);
            x += wide + 13.0;
        }
    });
}

#[derive(Default)]
pub struct ListState {
    found: RefCell<Found>,
    rows: RefCell<Vec<Retained<Row>>>,
    selected: Cell<Option<usize>>,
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
            let n = self.ivars().found.borrow().heights.at(at.y);
            if self.contains(n, at.y) {
                self.choose(n);
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            match event.keyCode() {
                125 => self.step(1),
                126 => self.step(-1),
                _ if event.characters().is_some_and(|typed| typed.to_string() == "/") => crate::with_window(|w| w.header.focus()),
                // SAFETY: hands a key we do not use to the superclass.
                _ => unsafe { msg_send![super(self), keyDown: event] },
            }
        }
    }
);

impl List {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> (Retained<NSScrollView>, Retained<Self>) {
        let this = Self::alloc(mtm).set_ivars(ListState::default());
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, WIDTH, 1.0)] };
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

    /// Shows another list from its top. A newer state of the same list keeps what is open and what is on the screen in place, and then this
    /// returns true.
    pub fn show(&self, found: Found) -> bool {
        let state = self.ivars();
        let mut top = 0.0;
        let same = {
            let old = state.found.borrow();
            let same = !old.rows.is_empty() && old.number == found.number;
            let now = |n: usize| old.rows.get(n).and_then(|was| place_of(*was, &found.rows));
            state.selected.set(state.selected.get().filter(|_| same).and_then(now));
            let seen = self.visibleRect().origin.y;
            if same && seen > 0.0 {
                let first = old.heights.at(seen);
                top = now(first).map_or(seen, |n| found.heights.top(n) + seen - old.heights.top(first));
            }
            same
        };
        self.setFrameSize(NSSize::new(WIDTH, found.heights.top(found.rows.len()).max(1.0)));
        *state.found.borrow_mut() = found;
        for row in state.rows.borrow().iter() {
            row.ivars().n.set(usize::MAX);
        }
        self.scroll_to(top);
        self.lay_out();
        same
    }

    /// Gives every place near the screen a row and returns the part that is ready.
    pub fn lay_out(&self) -> NSRect {
        let state = self.ivars();
        let found = state.found.borrow();
        let seen = self.visibleRect();
        let first = found.heights.at((seen.origin.y - AHEAD).max(0.0));
        let last = (found.heights.at(seen.origin.y + seen.size.height + AHEAD) + 1).min(found.rows.len());
        let mut rows = state.rows.borrow_mut();
        let (mut missing, mut free) = ((first..last).collect::<Vec<_>>(), Vec::new());
        for (slot, row) in rows.iter().enumerate() {
            let n = row.ivars().n.get();
            if (first..last).contains(&n) { missing.retain(|&m| m != n) } else { free.push(slot) }
        }
        crate::with_mails(|mails| {
            for n in missing {
                let slot = free.pop().unwrap_or_else(|| {
                    let row = Row::new(self.mtm());
                    self.addSubview(&row);
                    rows.push(row);
                    rows.len() - 1
                });
                let (row, top) = (&rows[slot], found.heights.top(n));
                let shown = row.ivars();
                shown.n.set(n);
                shown.selected.set(state.selected.get() == Some(n));
                let line = mails.line(found.rows[n]);
                shown.bar.set(found.place.account.is_none().then(|| mails.color(line.account)));
                *shown.line.borrow_mut() = line;
                shown.marks.borrow_mut().clone_from(&found.marks);
                row.setFrame(rect(0.0, top, WIDTH, found.heights.top(n + 1) - top));
                row.setHidden(false);
                row.setNeedsDisplay(true);
            }
        });
        // A shorter list leaves rows over that must not stay on the screen.
        for slot in free {
            rows[slot].ivars().n.set(usize::MAX);
            rows[slot].setHidden(true);
        }
        let top = found.heights.top(first);
        rect(0.0, top, WIDTH, found.heights.top(last) - top)
    }

    fn contains(&self, n: usize, y: f64) -> bool {
        let found = self.ivars().found.borrow();
        n < found.rows.len() && (found.heights.top(n)..found.heights.top(n + 1)).contains(&y)
    }

    pub fn len(&self) -> usize {
        self.ivars().found.borrow().rows.len()
    }

    /// The mail that stands for line `n`.
    pub fn mail(&self, n: usize) -> Option<u32> {
        self.ivars().found.borrow().rows.get(n).map(|row| row.mail)
    }

    /// The line of a conversation, which shows one of these mails.
    pub fn find(&self, mails: &[u32]) -> Option<usize> {
        self.ivars().found.borrow().rows.iter().position(|row| mails.contains(&row.mail))
    }

    /// The mails below and above the open one, which are likely next.
    pub fn neighbours(&self) -> Vec<u32> {
        let Some(n) = self.ivars().selected.get() else { return vec![] };
        [Some(n + 1), n.checked_sub(1)].into_iter().flatten().filter_map(|n| self.mail(n)).collect()
    }

    pub fn choose(&self, n: usize) {
        let Some(mail) = self.mail(n) else { return };
        let before = self.ivars().selected.replace(Some(n));
        for row in self.ivars().rows.borrow().iter() {
            let state = row.ivars();
            if state.n.get() == n || Some(state.n.get()) == before {
                state.selected.set(state.n.get() == n);
                row.setNeedsDisplay(true);
            }
        }
        crate::with_window(|w| w.reader.open(mail));
    }

    pub fn step(&self, by: isize) {
        let Some(last) = self.len().checked_sub(1) else { return };
        let next = self.ivars().selected.get().map_or(0, |now| now.saturating_add_signed(by).min(last));
        self.reveal(next);
        self.choose(next);
    }

    fn reveal(&self, n: usize) {
        let (top, bottom) = {
            let found = self.ivars().found.borrow();
            (found.heights.top(n), found.heights.top(n + 1))
        };
        self.scrollRectToVisible(rect(0.0, top, WIDTH, bottom - top));
    }

    pub fn show_from(&self, n: usize) {
        let top = self.ivars().found.borrow().heights.top(n);
        self.scroll_to(top);
    }

    pub fn scroll_to(&self, y: f64) {
        self.scrollPoint(NSPoint::new(0.0, y));
    }

    pub fn rows(&self) -> usize {
        self.ivars().rows.borrow().len()
    }
}
