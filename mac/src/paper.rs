//! What scrolls in the pane on the right: the subject of a conversation, its mails under each other, and the two buttons to answer.
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use engine::changes::Action;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSCursor, NSEvent, NSMenu, NSMenuItem, NSPasteboard, NSPasteboardTypeString, NSScrollElasticity, NSScrollView, NSScrollerStyle, NSView, NSWorkspace, NSViewBoundsDidChangeNotification};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL, NSNotification, NSNotificationCenter};

use crate::draw::{Pen, rect, themed};
use crate::mails::{Letter, Talk};
use crate::pages::Page;
use crate::scenes::{self, Spot};
use crate::tiles;
use crate::touch::{Touch, fade};
use crate::web::Web;

/// What a mail without any rules of its own looks like.
pub const BASE: &str = "<style>body{margin:0;font:14px -apple-system}</style>";

const SIDE: f64 = 30.0;
const TOP: f64 = 21.0;
/// From one closed mail to the next.
const STEP: f64 = 66.0;
/// From the top of an open mail to its text.
const HEAD: f64 = 74.0;
const BUTTON: (f64, f64) = (150.0, 45.0);
/// How high an open mail is thought to be until it is laid out.
const GUESS: f64 = 200.0;

/// Something to press.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    /// Opens or closes a mail of the conversation.
    Toggle(usize),
    /// Shows the older mails that stand behind a number.
    More,
    All,
    Reply(u32),
    Forward(u32),
    Menu(u32),
}

/// The menu of a mail. The first two are answers and have no action.
const MORE: [(&str, Action); 7] = [
    ("Reply", Action::Read), ("Forward", Action::Read), ("Archive", Action::Archive), ("Flag", Action::Flag), ("Mark as Unread", Action::Unread),
    ("Mark as Spam", Action::Spam), ("Move to Trash", Action::Trash),
];

struct Part {
    letter: Letter,
    open: bool,
    /// Its place on the paper. Zero high means that it stands behind the number.
    top: f64,
    high: f64,
    page: Option<Rc<Page>>,
    /// The height of the web view, for a mail that needs one.
    web: Option<f64>,
}

#[derive(Default)]
pub struct State {
    subject: RefCell<String>,
    /// The mail that was asked for.
    mail: Cell<Option<u32>>,
    parts: RefCell<Vec<Part>>,
    aside: Cell<usize>,
    /// The older mails between the first and the last closed one are drawn as a number.
    folded: Cell<bool>,
    press: RefCell<Vec<(CGRect, Press)>>,
    touch: Touch,
    /// Chosen text: which part, where the choosing began and where it is now.
    chosen: Cell<Option<(usize, Spot, Spot)>>,
    held: Cell<bool>,
    moved: Cell<bool>,
    web: OnceCell<Retained<Web>>,
    /// The mail whose first picture on the screen has not been told yet.
    fresh: Cell<Option<u32>>,
    /// The part beyond the screen is about to be drawn.
    ahead: Cell<bool>,
}

/// So much of a window is kept ready above and below it.
const AHEAD: f64 = 0.5;

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailPaper"]
    #[ivars = State]
    pub struct Paper;

    impl Paper {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(isOpaque))]
        fn is_opaque(&self) -> bool {
            true
        }

        #[unsafe(method(setFrameSize:))]
        fn set_size(&self, size: NSSize) {
            let was = self.frame().size.width;
            // SAFETY: the method of the class above takes the same size.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            if was != size.width {
                crate::with_window(|w| w.reader.resized());
            }
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool {
            true
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_layer(&self) -> bool {
            true
        }

        /// What is on the screen comes first. The rest follows in a moment, unless this one is old again by then.
        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            self.cover(0.0, true);
            if !self.ivars().ahead.replace(true) {
                let soon = dispatch2::DispatchTime::try_from(std::time::Duration::from_millis(100)).unwrap_or(dispatch2::DispatchTime::NOW);
                let _ = dispatch2::DispatchQueue::main().after(soon, || crate::with_window(|w| w.reader.ahead()));
            }
        }

        #[unsafe(method(scrolled:))]
        fn scrolled(&self, _note: &NSNotification) {
            self.cover(AHEAD, false);
        }

        /// AppKit would have several windows ahead ready and keep all of it. Half a window on each side is enough, because a page is drawn in a
        /// few milliseconds.
        #[unsafe(method(prepareContentInRect:))]
        fn prepare_content(&self, _area: NSRect) {
            let ready = self.cover(AHEAD, false);
            // SAFETY: the method of the superclass takes the same rectangle.
            unsafe { msg_send![super(self), prepareContentInRect: ready] }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.point(self.at(event));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().touch.over(self, None);
            NSCursor::arrowCursor().set();
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(self));
            }
            let (at, state) = (self.at(event), self.ivars());
            if let Some(press) = self.pressed(at) {
                return state.touch.down(self, Some(press));
            }
            let had = state.chosen.take().is_some();
            state.moved.set(false);
            state.held.set(true);
            if let Some((part, spot, on)) = self.text(at) {
                let clicks = event.clickCount();
                if clicks > 1 && on {
                    let page = state.parts.borrow()[part].page.clone();
                    if let Some(page) = page {
                        let (from, till) = scenes::around(&page, spot, clicks > 2);
                        state.chosen.set(Some((part, from, till)));
                        state.moved.set(true);
                    }
                } else {
                    state.chosen.set(Some((part, spot, spot)));
                }
            }
            if had || event.clickCount() > 1 {
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let state = self.ivars();
            let Some((part, from, last)) = state.chosen.get().filter(|_| state.held.get()) else { return };
            self.autoscroll(event);
            let at = self.at(event);
            let spot = {
                let parts = state.parts.borrow();
                parts[part].page.as_ref().and_then(|page| scenes::nearest(page, at.x - SIDE, at.y - parts[part].top - HEAD))
            };
            if let Some((spot, _)) = spot.filter(|(spot, _)| *spot != last) {
                state.moved.set(true);
                state.chosen.set(Some((part, from, spot)));
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let (at, state) = (self.at(event), self.ivars());
            state.held.set(false);
            if let Some(press) = state.touch.up(self, self.pressed(at)) {
                let press = state.press.borrow().get(press).map(|(_, press)| *press);
                return press.into_iter().for_each(|press| self.act(press, event));
            }
            if !state.moved.get() {
                state.chosen.set(None);
                if let Some(address) = self.link(at) {
                    open(&address);
                }
            }
        }

        #[unsafe(method_id(menuForEvent:))]
        fn menu_for(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
            let mtm = self.mtm();
            let menu = NSMenu::new(mtm);
            let add = |name: &str, action, about: Option<&str>| {
                // SAFETY: the methods exist in this class and take the sender.
                let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(name), Some(action), &NSString::new()) };
                if let Some(about) = about {
                    // SAFETY: any object may be kept with a menu item.
                    unsafe { item.setRepresentedObject(Some(&NSString::from_str(about))) };
                }
                menu.addItem(&item);
            };
            if let Some(address) = self.link(self.at(event)) {
                add("Open Link", objc2::sel!(openLink:), Some(&address));
                add("Copy Link", objc2::sel!(copyLink:), Some(&address));
            }
            if self.ivars().chosen.get().is_some_and(|(_, from, till)| from != till) {
                add("Copy", objc2::sel!(copy:), None);
            }
            add("Select All", objc2::sel!(selectAll:), None);
            Some(menu)
        }

        #[unsafe(method(doMore:))]
        fn do_more(&self, item: &NSMenuItem) {
            let (kind, mail) = (item.tag() as usize & 15, (item.tag() >> 4) as u32);
            crate::with_window(|w| match kind {
                0 => w.reader.answer(mail, false),
                1 => w.reader.answer(mail, true),
                kind => w.act(mail, MORE[kind].1),
            });
        }

        #[unsafe(method(openLink:))]
        fn open_link(&self, item: &NSMenuItem) {
            if let Some(address) = item.representedObject().and_then(|address| address.downcast::<NSString>().ok()) {
                open(&address.to_string());
            }
        }

        #[unsafe(method(copyLink:))]
        fn copy_link(&self, item: &NSMenuItem) {
            if let Some(address) = item.representedObject().and_then(|address| address.downcast::<NSString>().ok()) {
                keep(&address.to_string());
            }
        }

        #[unsafe(method(copy:))]
        fn copy(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            if let Some(text) = self.chosen_text() {
                keep(&text);
            }
        }

        #[unsafe(method(selectAll:))]
        fn select_all(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            let state = self.ivars();
            let last = {
                let parts = state.parts.borrow();
                parts.iter().rposition(|part| part.open).and_then(|at| {
                    let scene = &parts[at].page.as_ref()?.scene;
                    let run = scene.runs.len().checked_sub(1)?;
                    Some((at, (0, 0), (run, scene.words(run).len())))
                })
            };
            state.chosen.set(last);
            self.setNeedsDisplay(true);
        }

        /// The arrows walk through the list, wherever the person clicked last.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            crate::with_window(|w| w.list.keyDown(event));
        }

        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Retained<NSString> {
            NSString::from_str("AXTextArea")
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str(&self.ivars().subject.borrow()))
        }

        #[unsafe(method_id(accessibilityValue))]
        fn value(&self) -> Option<Retained<objc2::runtime::AnyObject>> {
            Some(NSString::from_str(&self.spoken()).into())
        }
    }
);

fn open(address: &str) {
    let small = address.to_ascii_lowercase();
    if ["http:", "https:", "mailto:"].iter().any(|kind| small.starts_with(kind))
        && let Some(url) = NSURL::URLWithString(&NSString::from_str(address))
    {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

fn keep(text: &str) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: the name is one that AppKit exports.
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
}

impl Paper {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> (Retained<NSScrollView>, Retained<Self>) {
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(State::default())), initWithFrame: rect(0.0, 0.0, frame.size.width, frame.size.height)] };
        Touch::watch(&this);
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setHasVerticalScroller(true);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setVerticalScrollElasticity(NSScrollElasticity::Allowed);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&this));
        let clip = scroll.contentView();
        clip.setPostsBoundsChangedNotifications(true);
        let object: &objc2::runtime::AnyObject = &clip;
        // SAFETY: `scrolled:` exists above and takes a notification. The paper lives as long as the program.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&this, objc2::sel!(scrolled:), Some(NSViewBoundsDidChangeNotification), Some(object));
        }
        this.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        (scroll, this)
    }

    /// Has the part on the screen ready, with `more` windows of it above and below.
    fn cover(&self, more: f64, again: bool) -> NSRect {
        let seen = self.visibleRect();
        let more = seen.size.height * more;
        let ready = rect(seen.origin.x, seen.origin.y - more, seen.size.width, seen.size.height + 2.0 * more);
        tiles::show(self, ready, again, &|pen, dirty| self.paint(pen, dirty));
        ready
    }

    pub fn ahead(&self) {
        self.ivars().ahead.set(false);
        self.cover(AHEAD, false);
    }

    /// How wide the text of a mail may be.
    pub fn room(&self) -> f32 {
        (self.frame().size.width - 2.0 * SIDE).max(100.0) as f32
    }

    /// Puts another conversation on the paper, or none.
    pub fn show(&self, talk: Option<Talk>, mail: Option<u32>) {
        let state = self.ivars();
        let talk = talk.unwrap_or(Talk { subject: String::new(), mails: vec![], aside: 0 });
        let last = talk.mails.len().saturating_sub(1);
        state.subject.replace(if talk.subject.is_empty() && !talk.mails.is_empty() { "(No Subject)".into() } else { talk.subject });
        state.mail.set(mail);
        state.fresh.set(mail);
        state.aside.set(talk.aside);
        state.chosen.set(None);
        let parts: Vec<_> = talk.mails.into_iter().enumerate()
            .map(|(at, letter)| Part { open: at == last || letter.unread, letter, top: 0.0, high: 0.0, page: None, web: None })
            .collect();
        // Up to three closed ones stand under each other.
        state.folded.set(parts.iter().take_while(|part| !part.open).count() > 3);
        state.parts.replace(parts);
        if let Some(web) = state.web.get() {
            web.setHidden(true);
        }
    }

    /// The open mails, the newest first, with what is allowed for their pictures.
    pub fn opened(&self) -> Vec<(u32, bool)> {
        self.ivars().parts.borrow().iter().rev().filter(|part| part.open).map(|part| (part.letter.id, part.letter.outside)).collect()
    }

    /// Takes a page that is ready. Says whether the mail is on the paper.
    pub fn take(&self, mail: u32, page: Rc<Page>) -> bool {
        let mut parts = self.ivars().parts.borrow_mut();
        let Some(part) = parts.iter_mut().find(|part| part.letter.id == mail) else { return false };
        part.page = Some(page);
        true
    }

    pub fn page(&self, mail: u32) -> Option<Rc<Page>> {
        self.ivars().parts.borrow().iter().find(|part| part.letter.id == mail).and_then(|part| part.page.clone())
    }

    /// Works out where everything stands, and keeps what the person reads where it is.
    pub fn place(&self, start: bool) {
        let state = self.ivars();
        let wide = self.frame().size.width;
        let seen = self.visibleRect();
        let anchor = self.anchor(seen.origin.y);
        let mut press = vec![];
        let mut last_top = 0.0;
        let mut y = TOP;
        {
            let mut parts = state.parts.borrow_mut();
            if !parts.is_empty() {
                let lines = themed(|t| Pen::lines(&t.subject, &state.subject.borrow(), wide - 2.0 * SIDE));
                y += 22.0 * lines.min(4) as f64 + 22.0;
            }
            if state.aside.get() > 0 {
                press.push((rect(wide - SIDE - 140.0, y - 6.0, 130.0, 25.0), Press::All));
                y += 50.0;
            }
            let closed = parts.iter().take_while(|part| !part.open).count();
            let count = parts.len();
            for (at, part) in parts.iter_mut().enumerate() {
                (part.top, part.high) = (y, 0.0);
                if state.folded.get() && at > 0 && at + 1 < closed {
                    if at == 1 {
                        press.push((rect(SIDE - 8.0, y - 8.0, wide - 2.0 * SIDE + 16.0, 56.0), Press::More));
                        y += STEP;
                    }
                    continue;
                }
                last_top = y;
                let id = part.letter.id;
                if !part.open {
                    part.high = 40.0;
                    press.push((rect(SIDE - 8.0, y - 8.0, wide - 2.0 * SIDE + 16.0, 56.0), Press::Toggle(at)));
                    y += STEP;
                    continue;
                }
                press.push((rect(wide - SIDE - 72.0, y + 1.0, 28.0, 28.0), Press::Reply(id)));
                press.push((rect(wide - SIDE - 28.0, y + 1.0, 28.0, 28.0), Press::Menu(id)));
                if count > 1 {
                    press.push((rect(SIDE - 8.0, y - 8.0, wide - 2.0 * SIDE - 90.0, 56.0), Press::Toggle(at)));
                }
                let unsure = part.page.as_ref().is_some_and(|page| page.scene.unsure);
                let text = part.web.filter(|_| unsure).or_else(|| part.page.as_ref().map(|page| f64::from(page.scene.height))).unwrap_or(GUESS);
                part.high = HEAD + text;
                y += part.high + 30.0;
            }
            if let Some(last) = parts.last() {
                press.push((rect(SIDE, y, BUTTON.0, BUTTON.1), Press::Reply(last.letter.id)));
                press.push((rect(SIDE + BUTTON.0 + 20.0, y, BUTTON.0, BUTTON.1), Press::Forward(last.letter.id)));
                y += BUTTON.1 + 30.0;
            }
        }
        state.press.replace(press);
        // SAFETY: the view is inside its scroll view for as long as the program runs.
        let window = self.enclosingScrollView().map_or(0.0, |scroll| scroll.contentSize().height);
        self.setFrameSize(NSSize::new(wide, y.max(window)));
        let to = if start {
            // The newest mail is what the person came for, with the one before it still in view.
            if last_top > window * 0.5 { last_top - STEP } else { 0.0 }
        } else {
            seen.origin.y + anchor.map_or(0.0, |(part, run, was)| self.stands(part, run).map_or(0.0, |now| now - was))
        };
        if (to - seen.origin.y).abs() > 0.5 {
            self.scrollPoint(NSPoint::new(0.0, to.max(0.0)));
        }
        self.fit_web();
        self.setNeedsDisplay(true);
    }

    /// The first line of text on the screen: its part, its run and its height on the paper.
    fn anchor(&self, top: f64) -> Option<(usize, usize, f64)> {
        let parts = self.ivars().parts.borrow();
        let (at, part) = parts.iter().enumerate().find(|(_, part)| part.open && part.top + part.high > top)?;
        let page = part.page.as_ref().filter(|_| part.top < top)?;
        let run = page.scene.runs.iter().position(|run| part.top + HEAD + f64::from(run.base) > top)?;
        Some((at, run, part.top + HEAD + f64::from(page.scene.runs[run].base)))
    }

    fn stands(&self, part: usize, run: usize) -> Option<f64> {
        let parts = self.ivars().parts.borrow();
        let part = parts.get(part)?;
        Some(part.top + HEAD + f64::from(part.page.as_ref()?.scene.runs.get(run)?.base))
    }

    // shortcut: one web view, so of two such mails that are open in one conversation only the newest is shown by it.
    fn fit_web(&self) {
        let state = self.ivars();
        let found = state.parts.borrow().iter().rev()
            .find(|part| part.open && part.page.as_ref().is_some_and(|page| page.scene.unsure))
            .map(|part| (part.letter.id, part.letter.outside, part.top, part.web));
        let Some((mail, outside, top, high)) = found else { return };
        let frame = rect(SIDE, top + HEAD, f64::from(self.room()), high.unwrap_or(GUESS));
        let web = state.web.get_or_init(|| Web::new(self.mtm(), self, frame));
        web.setFrame(frame);
        if high.is_none() {
            let mut body = String::new();
            crate::with_mails(|mails| body = mails.body(mail));
            web.show(mail, &body, outside);
            // Shown once its height is known.
            state.parts.borrow_mut().iter_mut().filter(|part| part.letter.id == mail).for_each(|part| part.web = Some(GUESS));
        }
    }

    /// The web view has worked out how high its mail is.
    pub fn web_height(&self, high: f64) {
        let state = self.ivars();
        let changed = {
            let mut parts = state.parts.borrow_mut();
            let part = parts.iter_mut().rev().find(|part| part.open && part.page.as_ref().is_some_and(|page| page.scene.unsure));
            part.is_some_and(|part| part.web.replace(high) != Some(high))
        };
        if let Some(web) = state.web.get() {
            web.setHidden(false);
        }
        if changed {
            self.place(false);
        }
    }

    pub fn web(&self) -> Option<&Web> {
        self.ivars().web.get().map(|web| &**web)
    }

    fn at(&self, event: &NSEvent) -> NSPoint {
        self.convertPoint_fromView(event.locationInWindow(), None)
    }

    fn pressed(&self, at: NSPoint) -> Option<usize> {
        let inside = |area: &CGRect| (area.origin.x..area.origin.x + area.size.width).contains(&at.x) && (area.origin.y..area.origin.y + area.size.height).contains(&at.y);
        self.ivars().press.borrow().iter().position(|(area, _)| inside(area))
    }

    /// The part under a point, with the point as its page counts.
    fn under(&self, at: NSPoint) -> Option<(usize, Rc<Page>, f64, f64)> {
        let parts = self.ivars().parts.borrow();
        let (n, part) = parts.iter().enumerate().find(|(_, part)| part.open && (part.top + HEAD - 10.0..part.top + part.high + 10.0).contains(&at.y))?;
        Some((n, part.page.clone().filter(|page| !page.scene.unsure)?, at.x - SIDE, at.y - part.top - HEAD))
    }

    fn text(&self, at: NSPoint) -> Option<(usize, Spot, bool)> {
        let (part, page, x, y) = self.under(at)?;
        scenes::nearest(&page, x, y).map(|(spot, on)| (part, spot, on))
    }

    fn link(&self, at: NSPoint) -> Option<String> {
        let (_, page, x, y) = self.under(at)?;
        scenes::link(&page, x, y).map(str::to_owned)
    }

    /// The pointer is here now: controls light up, links get a hand and text gets its beam.
    fn point(&self, at: NSPoint) {
        let press = self.pressed(at);
        self.ivars().touch.over(self, press);
        let link = if press.is_none() { self.link(at) } else { None };
        // Where a link leads can be read before it is pressed.
        self.setToolTip(link.as_deref().map(NSString::from_str).as_deref());
        let cursor = if press.is_some() || link.is_some() {
            NSCursor::pointingHandCursor()
        } else if self.text(at).is_some_and(|(_, _, on)| on) {
            NSCursor::IBeamCursor()
        } else {
            NSCursor::arrowCursor()
        };
        cursor.set();
    }

    fn chosen_text(&self) -> Option<String> {
        let (part, a, b) = self.ivars().chosen.get()?;
        let parts = self.ivars().parts.borrow();
        let text = parts.get(part)?.page.as_ref()?.scene.copy(a.min(b), a.max(b));
        Some(text).filter(|text| !text.is_empty())
    }

    /// The whole conversation as text, for VoiceOver.
    fn spoken(&self) -> String {
        let parts = self.ivars().parts.borrow();
        let mut out = String::new();
        for part in parts.iter().filter(|part| part.high > 0.0) {
            out += &format!("{}, {}\n", part.letter.from, part.letter.time);
            match part.page.as_ref().filter(|_| part.open) {
                Some(page) if !page.scene.runs.is_empty() => {
                    let last = page.scene.runs.len() - 1;
                    out += &page.scene.copy((0, 0), (last, usize::MAX));
                }
                _ => out += &part.letter.preview,
            }
            out.push('\n');
        }
        out
    }

    fn act(&self, press: Press, event: &NSEvent) {
        let state = self.ivars();
        match press {
            Press::Toggle(at) => {
                {
                    let mut parts = state.parts.borrow_mut();
                    parts[at].open = !parts[at].open;
                }
                state.folded.set(state.folded.get() && state.parts.borrow().iter().take_while(|part| !part.open).count() > 3);
                state.chosen.set(None);
                fade(self);
                crate::with_window(|w| w.reader.fill());
            }
            Press::More => {
                state.folded.set(false);
                fade(self);
                self.place(false);
            }
            Press::All => {
                if let Some(mail) = state.mail.get() {
                    fade(self);
                    crate::with_window(|w| w.reader.show(mail, true));
                }
            }
            Press::Reply(mail) => crate::with_window(|w| w.reader.answer(mail, false)),
            Press::Forward(mail) => crate::with_window(|w| w.reader.answer(mail, true)),
            Press::Menu(mail) => self.more(mail, event),
        }
    }

    fn more(&self, mail: u32, event: &NSEvent) {
        let mtm = self.mtm();
        let menu = NSMenu::new(mtm);
        for (n, (name, _)) in MORE.iter().enumerate() {
            if n == 2 {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
            }
            // SAFETY: the method exists above and takes the item.
            let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(name), Some(objc2::sel!(doMore:)), &NSString::new()) };
            item.setTag(n as isize | (mail as isize) << 4);
            menu.addItem(&item);
        }
        NSMenu::popUpContextMenu_withEvent_forView(&menu, event, self);
    }

    fn paint(&self, pen: &Pen, dirty: CGRect) {
        let state = self.ivars();
        let wide = self.frame().size.width;
        let parts = state.parts.borrow();
        themed(|t| {
            pen.fill(dirty, &t.white);
            if parts.is_empty() {
                return;
            }
            let subject = state.subject.borrow();
            if dirty.origin.y < TOP + 4.0 * 22.0 {
                pen.paragraph(&t.subject, &t.text, &subject, SIDE, TOP, 22.0, wide - 2.0 * SIDE, 4);
            }
            let press = state.press.borrow();
            let place = |wanted: Press| press.iter().position(|(_, one)| *one == wanted);
            if state.aside.get() > 0
                && let Some(at) = place(Press::All)
            {
                let y = press[at].0.origin.y - 5.0;
                pen.round(rect(SIDE, y, wide - 2.0 * SIDE, 35.0), 3.0, &t.band);
                let text = format!("{} messages in this thread are hidden because it was moved to trash or spam.", state.aside.get());
                pen.text(&t.note, &t.grey, &text, SIDE + 12.0, y, 35.0, wide - 2.0 * SIDE - 170.0);
                pen.text_right(&t.note, &t.accent, "Show all messages", wide - SIDE - 12.0, y, 35.0);
            }
            for (at, part) in parts.iter().enumerate() {
                let y = part.top;
                if y > dirty.origin.y + dirty.size.height || y + part.high.max(STEP) < dirty.origin.y {
                    continue;
                }
                if part.high == 0.0 {
                    if at == 1
                        && let Some(n) = place(Press::More)
                    {
                        state.touch.draw(pen, t, n, press[n].0, 8.0);
                        let hidden = parts.iter().filter(|part| part.high == 0.0).count().to_string();
                        pen.disc(rect(SIDE, y, 40.0, 40.0), &t.light);
                        let w = t.note.width(&hidden);
                        pen.text(&t.note, &t.white, &hidden, SIDE + 20.0 - w / 2.0, y, 40.0, 40.0);
                        pen.text(&t.note, &t.older, "more emails", SIDE + 56.0, y, 40.0, 200.0);
                    }
                    continue;
                }
                let letter = &part.letter;
                if let Some(n) = place(Press::Toggle(at)) {
                    state.touch.draw(pen, t, n, press[n].0, 8.0);
                }
                pen.gradient(rect(SIDE, y, 40.0, 40.0), letter.disc.0, (letter.disc.1, 1.0), true, false, 1.0);
                let w = t.initial.width(&letter.letter);
                pen.text(&t.initial, &t.white, &letter.letter, SIDE + 20.0 - w / 2.0, y, 40.0, 40.0);
                let (left, right) = (SIDE + 56.0, wide - SIDE);
                if !part.open {
                    let date = pen.text_right(&t.note, &t.oldest, &letter.short, right, y + 2.0, 18.0);
                    pen.text(&t.strong, &t.older, &letter.from, left, y + 1.0, 20.0, right - left - date - 16.0);
                    pen.text(&t.note, &t.oldest, &letter.preview.replace('\n', " "), left, y + 21.0, 20.0, right - left);
                    continue;
                }
                for (icon, wanted) in [(&t.icons.reply, Press::Reply(letter.id)), (&t.icons.more, Press::Menu(letter.id))] {
                    // The first one with this meaning belongs to the head, the last mail has it again under its text.
                    if let Some(n) = place(wanted) {
                        let area = press[n].0;
                        state.touch.draw(pen, t, n, area, 8.0);
                        pen.icon(icon, area.origin.x + 2.0, area.origin.y + 2.0, 24.0, &t.light);
                    }
                }
                let time = pen.text_right(&t.note, &t.grey, &letter.time, right - 88.0, y + 5.0, 20.0);
                let room = right - left - 88.0 - time - 16.0;
                pen.text(&t.strong, &t.text, &letter.from, left, y + 1.0, 20.0, room);
                pen.text(&t.note, &t.grey, &letter.to, left, y + 21.0, 20.0, room);
                if let Some(page) = part.page.as_ref().filter(|page| !page.scene.unsure) {
                    let chosen = state.chosen.get().filter(|(one, a, b)| *one == at && a != b).map(|(_, a, b)| (a.min(b), a.max(b)));
                    crate::with_window(|w| scenes::draw(pen, page, &w.reader.pictures, letter.id, (SIDE, y + HEAD), dirty, chosen));
                    if (state.fresh.get() == Some(letter.id) || at + 1 == parts.len())
                        && let Some(mail) = state.fresh.take()
                    {
                        // Told after this picture has gone to the screen.
                        dispatch2::DispatchQueue::main().exec_async(move || crate::with_window(|w| w.reader.painted(mail)));
                    }
                }
            }
            for (name, icon, wanted) in [("Reply", &t.icons.reply, 0), ("Forward", &t.icons.forward, 1)] {
                let n = press.len() - 2 + wanted;
                let area = press[n].0;
                state.touch.draw(pen, t, n, area, 5.0);
                pen.border(area, 5.0, &t.line);
                pen.icon(icon, area.origin.x + 21.0, area.origin.y + 10.5, 24.0, &t.light);
                pen.text(&t.answer, &t.grey, name, area.origin.x + 60.0, area.origin.y, area.size.height, area.size.width - 60.0);
            }
        });
    }
}
