//! The list of conversations. Only the rows near the screen exist. Each is one layer that is drawn once and then only moved, so scrolling
//! costs almost nothing however long the list is.
use std::cell::{Cell, OnceCell, RefCell};
use std::ptr::{NonNull, null_mut};

use block2::RcBlock;
use engine::changes::Action;
use engine::heights::ROW;
use engine::index::{FLAGGED, INBOX, TRASH, UNREAD, place_of};
use engine::line::Line;
use engine::when;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSEvent, NSEventMask, NSEventPhase, NSScrollElasticity, NSScrollView, NSScrollerStyle, NSView, NSViewBoundsDidChangeNotification,
    NSViewFrameDidChangeNotification, NSViewLayerContentsRedrawPolicy, NSWindowOrderingMode,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObjectProtocol, NSPoint, NSRect, NSSize};

use crate::draw::{Pen, rect, rgb, themed};
use crate::mails::Found;
use crate::settings;
use crate::tiles;
use crate::touch::{fade, glide};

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

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            tiles::show(self, self.bounds(), true, &|pen, _| draw_row(pen, self.ivars(), self.frame().size.height));
        }
    }
);

impl Row {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RowState { n: Cell::new(usize::MAX), line: RefCell::default(), bar: Cell::new(None), marks: RefCell::default(), selected: Cell::new(false) });
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, WIDTH, ROW)] };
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

/// A swipe that is under way.
#[derive(Clone, Copy)]
struct Swipe {
    n: usize,
    mail: u32,
    /// How far the fingers have taken it.
    x: f64,
    /// What happens when they let go now.
    does: Option<Action>,
}

/// The first bit of a swipe moves nothing, and from here on letting go does the short or the long action. From Edison's `swipe-container.jsx`.
const SLACK: f64 = 25.0;
const SHORT: f64 = 66.0;
const LONG: f64 = SHORT * 1.6;

/// What an action looks like behind a row, with Edison's words and colours.
fn look(action: Action) -> (&'static str, u32) {
    match action {
        Action::Archive => ("Archive", 0x61d570),
        Action::Trash => ("Trash", 0xe55049),
        Action::Flag => ("Flag", 0xec994d),
        Action::Unflag => ("Unflag", 0xec994d),
        Action::Unread => ("Unread", 0x0098ff),
        _ => ("Read", 0x0098ff),
    }
}

/// The action behind the row, whether letting go does it, and whether the row went to the right.
#[derive(Default)]
pub struct UnderState(Cell<Option<(Action, bool, bool)>>);

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailUnderRow"]
    #[ivars = UnderState]
    pub struct Under;

    impl Under {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let (Some(pen), Some((action, sure, right))) = (Pen::current(), self.ivars().0.get()) else { return };
            let (name, color) = look(action);
            let (wide, middle) = (self.bounds().size.width, self.bounds().size.height / 2.0);
            themed(|t| {
                pen.fill(self.bounds(), &rgb(if sure { color } else { 0xe6e6e6 }));
                let icon = match action {
                    Action::Archive => &t.icons.archive,
                    Action::Trash => &t.icons.trash,
                    Action::Flag | Action::Unflag => &t.icons.flag,
                    Action::Unread => &t.icons.unread,
                    _ => &t.icons.read,
                };
                if right {
                    pen.icon(icon, 10.0, middle - 22.0, 44.0, &t.white);
                    pen.text(&t.swipe, &t.white, name, 54.0, middle - 8.0, 16.0, 96.0);
                } else {
                    pen.icon(icon, wide - 54.0, middle - 22.0, 44.0, &t.white);
                    pen.text_right(&t.swipe, &t.white, name, wide - 54.0, middle - 8.0, 16.0);
                }
            });
        }
    }
);

/// What became of the list on the screen.
pub enum Shown {
    /// Another one took its place.
    Other,
    /// It is a newer state of the same one.
    Same,
    /// The same, but the open conversation is no longer in it. It was here.
    Gone(usize),
}

#[derive(Default)]
pub struct ListState {
    found: RefCell<Found>,
    rows: RefCell<Vec<Retained<Row>>>,
    selected: Cell<Option<usize>>,
    swipe: Cell<Option<Swipe>>,
    /// The fingers on the trackpad move sideways, so nothing scrolls until they are back.
    sideways: Cell<bool>,
    under: OnceCell<Retained<Under>>,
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

        /// From the Edit menu, as long as nobody types.
        #[unsafe(method(undo:))]
        fn undo(&self, _sender: Option<&AnyObject>) {
            crate::with_mails(|mails| mails.tell(Event::Undo));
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
        let under = Under::alloc(mtm).set_ivars(UnderState::default());
        // SAFETY: the usual way to make a view.
        let under: Retained<Under> = unsafe { msg_send![super(under), initWithFrame: rect(0.0, 0.0, WIDTH, ROW)] };
        under.setHidden(true);
        this.addSubview_positioned_relativeTo(&under, NSWindowOrderingMode::Below, None);
        this.ivars().under.set(under).ok();
        // A view that overrides `scrollWheel:` loses AppKit's fast scrolling, so swipes are picked out before they get there.
        let list = this.clone();
        let first = RcBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: AppKit hands over a valid event.
            if list.swiped(unsafe { event.as_ref() }) { null_mut() } else { event.as_ptr() }
        });
        // SAFETY: the block gives back the event that it got, or null. It stays for as long as the program runs.
        std::mem::forget(unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::ScrollWheel, &first) });
        (scroll, this)
    }

    fn row(&self, n: usize) -> Option<Retained<Row>> {
        self.ivars().rows.borrow().iter().find(|row| row.ivars().n.get() == n).cloned()
    }

    /// Whether this event belongs to a swipe over a row and not to scrolling.
    fn swiped(&self, event: &NSEvent) -> bool {
        let (state, phase) = (self.ivars(), event.phase());
        if phase.contains(NSEventPhase::Began) {
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            let n = state.found.borrow().heights.at(at.y);
            let seen = self.visibleRect();
            let here = event.window(self.mtm()) == self.window()
                && (seen.origin.x..seen.origin.x + seen.size.width).contains(&at.x)
                && (seen.origin.y..seen.origin.y + seen.size.height).contains(&at.y)
                && self.contains(n, at.y);
            let sideways = event.scrollingDeltaX().abs() > event.scrollingDeltaY().abs();
            state.sideways.set(here && sideways && settings::with(|settings| settings.swipe_actions));
            state.swipe.set(self.mail(n).filter(|_| state.sideways.get()).map(|mail| Swipe { n, mail, x: 0.0, does: None }));
        }
        if !state.sideways.get() || phase.is_empty() && event.momentumPhase().is_empty() {
            return false;
        }
        if phase.intersects(NSEventPhase::Ended | NSEventPhase::Cancelled) {
            self.let_go();
        } else if !phase.is_empty() && let Some(swipe) = state.swipe.get() {
            let speed = event.scrollingDeltaX() / if event.isDirectionInvertedFromDevice() { 3.0 } else { -3.0 };
            self.pull(swipe, speed);
        }
        true
    }

    /// Moves the row with the fingers and shows what letting go would do.
    fn pull(&self, mut swipe: Swipe, speed: f64) {
        let state = self.ivars();
        let (Some(row), Some(under)) = (self.row(swipe.n), state.under.get()) else { return };
        let slack = |x: f64| (x.abs() - SLACK).max(0.0).copysign(x);
        swipe.x = (swipe.x + speed).clamp(-WIDTH - SLACK, WIDTH + SLACK);
        let (x, ahead) = (slack(swipe.x), slack(swipe.x) + speed * 8.0);
        let right = x > 0.0;
        let flags = state.found.borrow().rows[swipe.n].flags;
        let named = |name: &str| match name {
            "archive" if flags & INBOX != 0 => Some(Action::Archive),
            "trash" if flags & TRASH == 0 => Some(Action::Trash),
            "read" => Some(if flags & UNREAD == 0 { Action::Unread } else { Action::Read }),
            "flag" => Some(if flags & FLAGGED == 0 { Action::Flag } else { Action::Unflag }),
            _ => None,
        };
        let (short, long) = settings::with(|s| if right { (named(&s.right_short_action), named(&s.right_long_action)) } else { (named(&s.left_short_action), named(&s.left_long_action)) });
        let action = if x.abs() > LONG { long.or(short) } else { short.or(long) };
        let sure = ahead.abs() > SHORT && (ahead > 0.0) == right;
        swipe.does = action.filter(|_| sure && x != 0.0);
        state.swipe.set(Some(swipe));
        // Without an action on this side the row stays.
        let x = if action.is_some() { x } else { 0.0 };
        let place = row.frame();
        row.setFrameOrigin(NSPoint::new(x, place.origin.y));
        let shown = action.filter(|_| x != 0.0).map(|action| (action, sure, right));
        if under.ivars().0.replace(shown) != shown {
            under.setFrame(rect(0.0, place.origin.y, WIDTH, place.size.height));
            fade(under);
        }
        under.setHidden(shown.is_none());
    }

    /// The fingers are up. A row that leaves the list goes all the way, any other one comes back.
    fn let_go(&self) {
        let Some(swipe) = self.ivars().swipe.take() else { return };
        let Some(row) = self.row(swipe.n) else { return };
        let leaves = matches!(swipe.does, Some(Action::Archive | Action::Trash));
        let to = NSPoint::new(if leaves { WIDTH.copysign(swipe.x) } else { 0.0 }, row.frame().origin.y);
        glide(0.18, move || row.animator().setFrameOrigin(to), move || {
            crate::with_window(|w| {
                if let Some(action) = swipe.does {
                    w.act(swipe.mail, action);
                } else if w.list.ivars().swipe.get().is_none() {
                    w.list.ivars().under.get().expect("made with the list").setHidden(true);
                }
            });
        });
    }

    /// Shows another list from its top. A newer state of the same list keeps what is open and what is on the screen in place, and the rows
    /// around a single change glide to their new places.
    pub fn show(&self, found: Found) -> Shown {
        let state = self.ivars();
        let (mut top, mut moved, chosen) = (0.0, None, state.selected.get());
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
            if same && old.rows.len().abs_diff(found.rows.len()) == 1 {
                let n = old.rows.iter().zip(found.rows.iter()).take_while(|(was, is)| was.thread == is.thread).count();
                if n >= old.heights.at(seen.max(0.0)) {
                    let long = if old.rows.len() > found.rows.len() { &old.heights } else { &found.heights };
                    moved = Some((n, (long.top(n + 1) - long.top(n)).copysign(old.rows.len() as f64 - found.rows.len() as f64)));
                }
            }
            same
        };
        self.setFrameSize(NSSize::new(WIDTH, found.heights.top(found.rows.len()).max(1.0)));
        *state.found.borrow_mut() = found;
        for row in state.rows.borrow().iter() {
            row.ivars().n.set(usize::MAX);
        }
        state.swipe.set(None);
        if let Some(under) = state.under.get() {
            under.setHidden(true);
        }
        self.scroll_to(top);
        self.lay_out();
        if let Some((from, by)) = moved {
            // The row that is new shows as the others uncover it.
            let from = if by < 0.0 { from + 1 } else { from };
            let rows: Vec<_> = state.rows.borrow().iter().filter(|row| (from..usize::MAX).contains(&row.ivars().n.get())).cloned().collect();
            let to = move |row: &Row, by: f64| NSPoint::new(0.0, row.frame().origin.y + by);
            rows.iter().for_each(|row| row.setFrameOrigin(to(row, by)));
            glide(0.2, move || rows.iter().for_each(|row| row.animator().setFrameOrigin(to(row, -by))), || {});
        }
        match (same, chosen, state.selected.get()) {
            (false, ..) => Shown::Other,
            (true, Some(n), None) => Shown::Gone(n),
            _ => Shown::Same,
        }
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
