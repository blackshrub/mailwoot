//! What stands in the place of the open mail while Subscriptions is chosen: everybody that the person can unsubscribe from, with what helps to
//! decide about them. Nothing here happens by itself, and no mail is put out of sight: it stays in the Inbox until the person says otherwise.
use std::cell::{Cell, RefCell};

use engine::changes::Action;
use engine::place::Folder;
use engine::store::Sender;
use engine::when;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, Message, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSAutoresizingMaskOptions as Fit, NSEvent, NSScrollElasticity, NSScrollView, NSScrollerStyle, NSView, NSViewBoundsDidChangeNotification, NSWindowOrderingMode};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize, NSString};

use crate::blank::wrap;
use crate::draw::{Pen, rect, themed};
use crate::touch::{Touch, fade};
use crate::{deed, grouped, settings, tiles, toast, with_mails, with_window};

const SIDE: f64 = 30.0;
const TOP: f64 = 21.0;
/// Where the words of a sender start.
const TEXT: f64 = SIDE + 52.0;
const ROW: f64 = 68.0;
const BUTTON: f64 = 28.0;
const GAP: f64 = 8.0;
/// A line of buttons under the words.
const LINE: f64 = BUTTON + 12.0;
/// With less room than this the buttons stand under the words.
const NARROW: f64 = 600.0;
const AHEAD: f64 = 0.5;

const ABOUT: &str = "Everybody you can unsubscribe from. Their mail stays in your Inbox until you decide.";
const QUIET: &str = "Auto-Read keeps their mail in the Inbox and marks it as read, what is there and what comes.";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Press {
    /// Shows the mail of this sender in the list, or everybody's again.
    Row,
    Quiet,
    Leave,
    Again,
    Clean,
    Block,
}

/// Something to press: where it is, what it does, to which sender, and the words on it.
struct Spot {
    area: CGRect,
    press: Press,
    sender: usize,
    words: String,
}

#[derive(Default)]
pub struct State {
    senders: RefCell<Vec<Sender>>,
    /// Where each sender starts and how high it is, in the order on the screen.
    rows: RefCell<Vec<(usize, f64, f64)>>,
    /// Whose mail the list showed when this was worked out.
    chosen: RefCell<Option<String>>,
    /// Where the ones that the person left begin.
    gone: Cell<Option<f64>>,
    spots: RefCell<Vec<Spot>>,
    touch: Touch,
    /// What the button went down on. The page may be another one when it comes up.
    held: RefCell<Option<(Press, String)>>,
}

thread_local! {
    static PAGE: RefCell<Option<(Retained<NSScrollView>, Retained<Subs>)>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailSubscriptions"]
    #[ivars = State]
    pub struct Subs;

    impl Subs {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            self.cover(0.0, true);
        }

        #[unsafe(method(scrolled:))]
        fn scrolled(&self, _note: &NSNotification) {
            self.cover(AHEAD, false);
        }

        /// As in the paper: AppKit would have several windows ahead ready and keep all of it.
        #[unsafe(method(prepareContentInRect:))]
        fn prepare_content(&self, _area: NSRect) {
            let ready = self.cover(AHEAD, false);
            // SAFETY: the method of the superclass takes the same rectangle.
            unsafe { msg_send![super(self), prepareContentInRect: ready] }
        }

        #[unsafe(method(setFrameSize:))]
        fn set_size(&self, size: NSSize) {
            let was = self.frame().size.width;
            // SAFETY: the method of the class above takes the same size.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            if was != size.width {
                self.place();
            }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.ivars().touch.over(self, self.at(event));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().touch.over(self, None);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let at = self.at(event);
            self.ivars().held.replace(at.and_then(|n| self.meant(n)));
            self.ivars().touch.down(self, at);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let (up, held) = (self.ivars().touch.up(self, self.at(event)), self.ivars().held.take());
            if let Some(n) = up && self.meant(n) == held {
                self.act(n);
            }
        }

        /// One for each thing to press, because they are drawn and are no views.
        #[unsafe(method_id(accessibilityChildren))]
        fn children(&self) -> Option<Retained<NSArray>> {
            let marks: Vec<Retained<AnyObject>> = (0..self.ivars().spots.borrow().len()).map(|n| Mark::new(self, n).into()).collect();
            Some(NSArray::from_retained_slice(&marks))
        }
    }
);

/// A sender or a button for VoiceOver.
pub struct MarkState {
    page: Retained<Subs>,
    n: usize,
}

define_class!(
    // SAFETY: NSAccessibilityElement may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(objc2_app_kit::NSAccessibilityElement))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailSubscriptionMark"]
    #[ivars = MarkState]
    struct Mark;

    impl Mark {
        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Retained<NSString> {
            NSString::from_str("AXButton")
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Option<Retained<NSString>> {
            self.words().as_deref().map(NSString::from_str)
        }

        #[unsafe(method(accessibilityFrame))]
        fn frame(&self) -> NSRect {
            let page = &self.ivars().page;
            let area = page.ivars().spots.borrow().get(self.ivars().n).map_or(NSRect::ZERO, |spot| spot.area);
            let area = page.convertRect_toView(area, None);
            page.window().map_or(area, |window| window.convertRectToScreen(area))
        }

        #[unsafe(method_id(accessibilityParent))]
        fn parent(&self) -> Option<Retained<AnyObject>> {
            Some(self.ivars().page.clone().into())
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            let (page, n) = (&self.ivars().page, self.ivars().n);
            let there = page.meant(n).is_some();
            if there {
                page.act(n);
            }
            there
        }
    }
);

impl Mark {
    fn words(&self) -> Option<String> {
        let state = self.ivars().page.ivars();
        let (spots, senders) = (state.spots.borrow(), state.senders.borrow());
        let spot = spots.get(self.ivars().n)?;
        let one = senders.get(spot.sender)?;
        Some(match spot.press {
            Press::Row => format!("{}, {}, {}", name(one), one.address, facts(one)),
            Press::Quiet => format!("{}, {}, {}", spot.words, name(one), if is_quiet(one) { "on" } else { "off" }),
            _ => format!("{}, {}", spot.words, name(one)),
        })
    }

    fn new(page: &Subs, n: usize) -> Retained<Self> {
        let this = Self::alloc(page.mtm()).set_ivars(MarkState { page: page.retain(), n });
        // SAFETY: the usual way to make an object.
        unsafe { msg_send![super(this), init] }
    }
}

fn name(one: &Sender) -> &str {
    if one.name.is_empty() { &one.address } else { &one.name }
}

fn is_quiet(one: &Sender) -> bool {
    settings::with(|settings| settings.quiet.contains(&one.address))
}

fn is_blocked(one: &Sender) -> bool {
    settings::with(|settings| settings.blocked.iter().any(|(who, _)| engine::worker::fits(who, &one.address)))
}

/// Every account that gets this mail has left.
fn is_gone(one: &Sender) -> bool {
    one.newest.is_empty()
}

fn count(n: usize) -> String {
    grouped(n as u64)
}

/// What helps to decide.
fn facts(one: &Sender) -> String {
    let now = when::now();
    if is_blocked(one) {
        return "Blocked. New mail goes to Trash.".into();
    }
    if is_gone(one) {
        let left = format!("Unsubscribed: {}.", when::in_mail(one.left, now));
        return match one.still {
            0 if now < one.left.saturating_add(engine::store::PATIENCE) => format!("{left} The last mail can take two weeks."),
            0 => format!("{left} It has stopped."),
            still => format!("{left} Still writes: {} since.", count(still as usize)),
        };
    }
    let mut said = match one.lately {
        0 => format!("Last mail: {}.", when::in_mail(one.last, now)),
        n if is_quiet(one) => format!("{} in 90 days, read by itself.", count(n as usize)),
        n => format!("{} in 90 days, you read {}.", count(n as usize), if one.read == 0 { "none".into() } else { count(one.read as usize) }),
    };
    if !one.inbox.is_empty() {
        said += &format!(" {} in your Inbox", count(one.inbox.len()));
        if !one.unread.is_empty() {
            said += &format!(", {} unread", count(one.unread.len()));
        }
        said += ".";
    }
    if one.accounts.len() > 1 {
        said += &format!(" To {} of your addresses.", one.accounts.len());
    }
    said
}

/// The buttons beside a sender, and the ones that come when it is chosen.
fn buttons(one: &Sender, chosen: bool) -> (Vec<(Press, String)>, Vec<(Press, String)>) {
    let clean = (!one.inbox.is_empty()).then(|| (Press::Clean, format!("Archive {}", count(one.inbox.len()))));
    let block = (!is_blocked(one)).then(|| (Press::Block, "Block\u{2026}".to_string()));
    let (mut first, mut more) = (vec![], vec![]);
    if is_gone(one) {
        first.extend(clean);
        if one.still > 0 { first.extend(block) } else { more.extend(block) }
        more.push((Press::Again, "Unsubscribe Again".into()));
    } else {
        first.extend([(Press::Quiet, "Auto-Read".to_string()), (Press::Leave, if deed::is_leaving(&one.address, None) { "Unsubscribing\u{2026}" } else { "Unsubscribe" }.to_string())]);
        more.extend(clean);
        more.extend(block);
    }
    (first, if chosen { more } else { vec![] })
}

fn wide_of(press: Press, words: &str, on: bool) -> f64 {
    themed(|t| t.label.width(words)) + 26.0 + if press == Press::Quiet && on { 18.0 } else { 0.0 }
}

/// Whose mail the list shows, when it was asked for one sender.
fn chosen() -> Option<String> {
    let mut typed = String::new();
    with_window(|w| typed = w.header.typed());
    typed.trim().strip_prefix("from:").map(str::to_string)
}

impl Subs {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> (Retained<NSScrollView>, Retained<Self>) {
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(State::default())), initWithFrame: rect(0.0, 0.0, frame.size.width, frame.size.height)] };
        this.setWantsLayer(true);
        Touch::watch(&this, false);
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setHasVerticalScroller(true);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setVerticalScrollElasticity(NSScrollElasticity::Allowed);
        scroll.setDrawsBackground(false);
        scroll.setAutoresizingMask(Fit::ViewWidthSizable | Fit::ViewHeightSizable);
        scroll.setDocumentView(Some(&this));
        let clip = scroll.contentView();
        clip.setPostsBoundsChangedNotifications(true);
        let object: &AnyObject = &clip;
        // SAFETY: `scrolled:` exists above and takes a notification. macOS forgets an observer that is gone.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&this, sel!(scrolled:), Some(NSViewBoundsDidChangeNotification), Some(object));
        }
        this.setAutoresizingMask(Fit::ViewWidthSizable);
        (scroll, this)
    }

    fn cover(&self, more: f64, again: bool) -> NSRect {
        let seen = self.visibleRect();
        let more = seen.size.height * more;
        let ready = rect(seen.origin.x, seen.origin.y - more, seen.size.width, seen.size.height + 2.0 * more);
        tiles::show(self, ready, again, &[], &|pen, dirty| self.paint(pen, dirty));
        ready
    }

    fn at(&self, event: &NSEvent) -> Option<usize> {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        // The buttons of a sender come before its row.
        self.ivars().spots.borrow().iter().position(|spot| {
            let (from, size) = (spot.area.origin, spot.area.size);
            (from.x..from.x + size.width).contains(&at.x) && (from.y..from.y + size.height).contains(&at.y)
        })
    }

    fn meant(&self, n: usize) -> Option<(Press, String)> {
        let (spots, senders) = (self.ivars().spots.borrow(), self.ivars().senders.borrow());
        let spot = spots.get(n)?;
        Some((spot.press, senders.get(spot.sender)?.address.clone()))
    }

    /// Works out where everything stands.
    fn place(&self) {
        let (state, wide, chosen) = (self.ivars(), self.frame().size.width, chosen());
        let senders = state.senders.borrow();
        let (mut rows, mut spots) = (vec![], vec![]);
        let mut y = TOP + 34.0 + themed(|t| [ABOUT, QUIET].map(|text| wrap(&t.side, text, wide - 2.0 * SIDE).len()).iter().sum::<usize>()) as f64 * 20.0 + 16.0;
        let narrow = wide < NARROW;
        state.gone.set(None);
        for gone in [false, true] {
            for (n, one) in senders.iter().enumerate().filter(|(_, one)| is_gone(one) == gone) {
                if gone && state.gone.get().is_none() {
                    y += 18.0;
                    state.gone.set(Some(y));
                    y += 30.0;
                }
                let (first, more) = buttons(one, chosen.as_ref() == Some(&one.address));
                let (quiet, mut high) = (is_quiet(one), ROW);
                let mut put = |words: Vec<(Press, String)>, mut x: f64, y: f64| {
                    for (press, words) in words {
                        let area = rect(x, y, wide_of(press, &words, quiet), BUTTON);
                        x += area.size.width + GAP;
                        spots.push(Spot { area, press, sender: n, words });
                    }
                };
                if narrow && !first.is_empty() {
                    put(first, TEXT, y + high - 6.0);
                    high += LINE - 6.0;
                } else {
                    let all: f64 = first.iter().map(|(press, words)| wide_of(*press, words, quiet) + GAP).sum();
                    put(first, wide - SIDE - all + GAP, y + (ROW - BUTTON) / 2.0);
                }
                if !more.is_empty() {
                    put(more, TEXT, y + high - 6.0);
                    high += LINE - 6.0;
                }
                spots.push(Spot { area: rect(SIDE - 12.0, y, wide - 2.0 * SIDE + 24.0, high), press: Press::Row, sender: n, words: String::new() });
                rows.push((n, y, high));
                y += high + 2.0;
            }
        }
        drop(senders);
        state.chosen.replace(chosen);
        state.rows.replace(rows);
        state.spots.replace(spots);
        let window = self.enclosingScrollView().map_or(0.0, |scroll| scroll.contentSize().height);
        self.setFrameSize(NSSize::new(wide, (y + 24.0).max(window)));
        self.setNeedsDisplay(true);
    }

    fn paint(&self, pen: &Pen, dirty: CGRect) {
        let (state, wide) = (self.ivars(), self.frame().size.width);
        let chosen = state.chosen.borrow();
        let (senders, spots) = (state.senders.borrow(), state.spots.borrow());
        let (top, end) = (dirty.origin.y, dirty.origin.y + dirty.size.height);
        themed(|t| {
            pen.fill(dirty, &t.white);
            pen.text(&t.subject, &t.text, Folder::Subscriptions.name(), SIDE, TOP, 26.0, wide - 2.0 * SIDE);
            let mut y = TOP + 34.0;
            for line in [ABOUT, QUIET].iter().flat_map(|text| wrap(&t.side, text, wide - 2.0 * SIDE)) {
                pen.text(&t.side, &t.grey, &line, SIDE, y, 20.0, wide - 2.0 * SIDE);
                y += 20.0;
            }
            if let Some(y) = state.gone.get() {
                pen.text(&t.heading, &t.text, "Unsubscribed", SIDE, y, 20.0, wide - 2.0 * SIDE);
            }
            for (n, y, _) in state.rows.borrow().iter().copied().filter(|(_, y, high)| y + high > top && *y < end) {
                let one = &senders[n];
                let own = |spot: &&(usize, &Spot)| spot.1.sender == n;
                let all: Vec<(usize, &Spot)> = spots.iter().enumerate().filter(|spot| own(&spot)).collect();
                if let Some((n, row)) = all.iter().find(|(_, spot)| spot.press == Press::Row) {
                    if chosen.as_ref() == Some(&one.address) {
                        pen.round(row.area, 12.0, &t.idle);
                    } else {
                        state.touch.draw(pen, t, *n, row.area, 12.0);
                    }
                }
                let (letter, colors) = engine::names::picture(&one.name, &one.address);
                pen.gradient(rect(SIDE, y + 14.0, 40.0, 40.0), colors.0, (colors.1, 1.0), true, false, 1.0);
                pen.text(&t.initial, &t.on_accent, &letter, SIDE + 20.0 - t.initial.width(&letter) / 2.0, y + 14.0, 40.0, 40.0);
                // The first button beside the words ends them.
                let beside = all.iter().filter(|(_, spot)| spot.press != Press::Row && spot.area.origin.y < y + ROW - BUTTON).map(|(_, spot)| spot.area.origin.x);
                let room = beside.fold(wide - SIDE, f64::min) - TEXT - 14.0;
                let used = pen.text(&t.strong, &t.text, name(one), TEXT, y + 14.0, 20.0, room);
                if !one.name.is_empty() && room - used > 60.0 {
                    pen.text(&t.note, &t.grey, &one.address, TEXT + used + 8.0, y + 14.0, 20.0, room - used - 8.0);
                }
                pen.text(&t.note, if one.still > 0 && is_gone(one) { &t.draft } else { &t.grey }, &facts(one), TEXT, y + 34.0, 20.0, room);
                for (n, spot) in all.iter().filter(|(_, spot)| spot.press != Press::Row) {
                    let (area, on) = (spot.area, spot.press == Press::Quiet && is_quiet(one));
                    pen.round(area, BUTTON / 2.0, if on { &t.accent } else { &t.field });
                    state.touch.draw(pen, t, *n, area, BUTTON / 2.0);
                    let (color, mut x) = (if on { &t.on_accent } else { &t.accent }, area.origin.x + 13.0);
                    if on {
                        pen.icon(&t.icons.check, x - 2.0, area.origin.y + 7.0, 14.0, color);
                        x += 18.0;
                    }
                    pen.text(&t.label, color, &spot.words, x, area.origin.y, BUTTON, area.size.width);
                }
            }
        });
    }

    fn act(&self, n: usize) {
        let Some((press, address)) = self.meant(n) else { return };
        let Some(one) = self.ivars().senders.borrow().iter().find(|one| one.address == address).cloned() else { return };
        match press {
            Press::Row => {
                let text = if chosen().as_ref() == Some(&address) { String::new() } else { format!("from:{address}") };
                with_window(|w| w.header.search(&text));
                self.place();
                fade(self);
            }
            Press::Quiet if is_quiet(&one) => deed::count_again(&address, name(&one)),
            Press::Quiet => deed::auto_read(&address, name(&one), one.unread.clone()),
            Press::Leave => leave(&one, &one.newest),
            Press::Again => leave(&one, &[one.mail]),
            Press::Clean => clean(name(&one), &one.inbox),
            Press::Block => deed::block(one.mail),
        }
    }
}

/// Tells the sender for every account that these mails came to. A sender that seems to be a false one must not learn that somebody reads it.
fn leave(one: &Sender, mails: &[u32]) {
    let mut fake = false;
    with_mails(|all| fake = mails.iter().any(|mail| all.is_fake(*mail)));
    if fake {
        let mail = one.mail;
        let text = "Unsubscribing would tell them that somebody reads this address. It is safer to block them.";
        return crate::ask(&format!("{} may be a fake sender", name(one)), text, &["Block\u{2026}".into()], move |_| {
            // The first question has to be gone before the next one can come.
            dispatch2::DispatchQueue::main().exec_async(move || deed::block(mail));
        });
    }
    mails.iter().for_each(|mail| deed::leave(*mail));
}

/// Takes these mails out of the Inbox, and no other mail of the same conversations.
pub fn clean(name: &str, mails: &[u32]) {
    let all = mails.to_vec();
    with_mails(|mails| mails.tell(Event::Act(all, Action::Archive)));
    let what = if mails.len() == 1 { "1 message".into() } else { format!("{} messages", count(mails.len())) };
    toast::show(&format!("Archived {what} from {name}"), Some(("Undo", Box::new(|| with_mails(|mails| mails.tell(Event::Undo))))), 5.0);
}

/// What lies in the Inbox from this address, as far as the page knows.
pub fn inbox(address: &str) -> Vec<u32> {
    PAGE.with_borrow(|page| page.as_ref().and_then(|(_, page)| page.ivars().senders.borrow().iter().find(|one| one.address == address).map(|one| one.inbox.clone()))).unwrap_or_default()
}

/// The engine worked out who writes.
pub fn told(senders: Vec<Sender>) {
    let page = PAGE.with_borrow(|page| page.as_ref().map(|(_, page)| page.clone()));
    if let Some(page) = page {
        let first = page.ivars().senders.replace(senders).is_empty();
        page.place();
        if !first {
            fade(&page);
        }
        settle();
    }
}

/// A setting that the page shows is another one now.
pub fn renew() {
    let page = PAGE.with_borrow(|page| page.as_ref().map(|(_, page)| page.clone()));
    if let Some(page) = page {
        with_mails(|mails| mails.watch_senders(true));
        page.place();
        fade(&page);
    }
}

/// Brings the page, or takes it away, after the place, the open mail or what is picked became another one.
pub fn settle() {
    let mut now = None;
    with_window(|w| now = Some((w.place().folder == Folder::Subscriptions, w.reader.is_free(), w.reader.scroll.clone())));
    let Some((here, free, under)) = now else { return };
    if !here {
        if let Some((scroll, _)) = PAGE.take() {
            scroll.removeFromSuperview();
            with_mails(|mails| mails.watch_senders(false));
        }
        return;
    }
    if PAGE.with_borrow(Option::is_none) {
        // SAFETY: the pane has been in its window since it was made.
        let Some(root) = (unsafe { under.superview() }) else { return };
        let (scroll, page) = Subs::new(under.mtm(), under.frame());
        root.addSubview_positioned_relativeTo(&scroll, NSWindowOrderingMode::Above, Some(&under));
        page.place();
        PAGE.set(Some((scroll, page)));
        with_mails(|mails| mails.watch_senders(true));
    }
    let Some((scroll, page)) = PAGE.with_borrow(Clone::clone) else { return };
    // Without anybody to show, the list says so.
    let hidden = !free || page.ivars().senders.borrow().is_empty();
    if scroll.isHidden() != hidden {
        scroll.setHidden(hidden);
    }
    if !hidden {
        // Another sender may be the chosen one, because the person typed something else.
        if *page.ivars().chosen.borrow() != chosen() {
            page.place();
        }
    }
}

/// For trials: where the first button with these words is in the window, or the first sender without any, while the page is on the screen.
pub fn find(words: &str) -> Option<NSPoint> {
    let (scroll, page) = PAGE.with_borrow(Clone::clone)?;
    let area = page.ivars().spots.borrow().iter().find(|spot| spot.words.starts_with(words) && (spot.press == Press::Row) == words.is_empty()).map(|spot| spot.area).filter(|_| !scroll.isHidden())?;
    Some(page.convertPoint_toView(NSPoint::new(area.origin.x + area.size.width / 2.0, area.origin.y + area.size.height / 2.0), None))
}

/// The same for the first button that has something to mark as read.
pub fn unread() -> Option<NSPoint> {
    let (_, page) = PAGE.with_borrow(Clone::clone)?;
    let senders = page.ivars().senders.borrow();
    let area = page.ivars().spots.borrow().iter().find(|spot| spot.press == Press::Quiet && senders.get(spot.sender).is_some_and(|one| !one.unread.is_empty())).map(|spot| spot.area)?;
    Some(page.convertPoint_toView(NSPoint::new(area.origin.x + area.size.width / 2.0, area.origin.y + area.size.height / 2.0), None))
}
