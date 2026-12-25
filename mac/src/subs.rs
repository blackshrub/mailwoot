//! What stands in the place of the open mail while Subscriptions is chosen: everybody that the person can unsubscribe from, with what helps to
//! decide about them. Nothing here happens by itself, and no mail is put out of sight: it stays in the Inbox until the person says otherwise.
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use engine::changes::Action;
use engine::leave::{Stage, Why};
use engine::place::Folder;
use engine::store::{PATIENCE, Sender};
use engine::when;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, Message, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAutoresizingMaskOptions as Fit, NSControlSize, NSEvent, NSEventModifierFlags as Held, NSProgressIndicator, NSProgressIndicatorStyle, NSScrollElasticity, NSScrollView,
    NSScrollerStyle, NSView, NSViewBoundsDidChangeNotification, NSWindowOrderingMode,
};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSNumber, NSPoint, NSRect, NSSize, NSString};

use crate::blank::wrap;
use crate::bulk::{Bulk, NARROW, Now};
use crate::draw::{Pen, rect, themed};
use crate::touch::{Touch, at_once, fade};
use crate::{deed, grouped, leaving, panes, settings, tiles, toast, with_mails, with_window};

pub const SIDE: f64 = 30.0;
const TOP: f64 = 6.0;
/// Where the picture of a sender starts, after the ring that picks it, and where the words do.
const DISC: f64 = SIDE + 30.0;
const TEXT: f64 = DISC + 52.0;
const ROW: f64 = 68.0;
const BUTTON: f64 = 28.0;
const GAP: f64 = 8.0;
/// A line of buttons under the words.
const LINE: f64 = BUTTON + 12.0;
const AHEAD: f64 = 0.5;

/// Which senders are shown.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Tab {
    #[default]
    All,
    /// Not one mail of them was read lately.
    Never,
    /// Leaving them came to nothing, or only the person can finish it.
    Needs,
    Gone,
    Blocked,
}

impl Tab {
    pub const ALL: [Self; 5] = [Self::All, Self::Never, Self::Needs, Self::Gone, Self::Blocked];

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Never => "Never Read",
            Self::Needs => "Needs You",
            Self::Gone => "Unsubscribed",
            Self::Blocked => "Blocked",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::All => "Everybody who still writes to you",
            Self::Never => "You read none of their mail in the last 90 days",
            Self::Needs => "Unsubscribing did not work yet",
            Self::Gone => "Whom you left, and whether they stopped",
            Self::Blocked => "Their new mail goes to Trash",
        }
    }

    /// When nobody is there.
    fn empty(self) -> &'static str {
        match self {
            Self::All => "Nobody is left to unsubscribe from.",
            Self::Never => "You read something from everybody who writes to you.",
            Self::Needs => "Nobody needs you here.",
            Self::Gone => "Whoever you unsubscribe from is listed here, with whether their mail really stopped.",
            Self::Blocked => "Nobody is blocked.",
        }
    }

    fn fits(self, one: &Sender, how: How) -> bool {
        let gone = matches!(how, How::Gone | How::Left(_));
        match self {
            Self::All => !gone && how != How::Blocked,
            Self::Never => !gone && how != How::Blocked && one.lately > 0 && one.read == 0 && !is_quiet(one),
            Self::Needs => matches!(how, How::Page(_) | How::Failed(_)) || how == How::Gone && one.still > 0,
            Self::Gone => gone,
            Self::Blocked => how == How::Blocked,
        }
    }
}

/// How it stands with a sender.
#[derive(Clone, Copy, PartialEq, Debug)]
enum How {
    /// It can be left.
    Open,
    /// It seems to be a false one, which must not learn that somebody reads it.
    Fake,
    Waits,
    Asks,
    /// Its page is being filled in.
    Reads,
    /// It took it just now. With `true` a mail asked for it.
    Left(bool),
    /// Only the person can go on, on its page. With `true` that has been opened.
    Page(bool),
    Failed(Why),
    /// Left before.
    Gone,
    Blocked,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Press {
    /// Shows the mail of this sender in the list, or everybody's again.
    Row,
    Pick,
    Quiet,
    Leave,
    Clean,
    Block,
    Unblock,
    /// Opens the page of the sender, or says that it was done there.
    Open,
    Finish,
}

/// Something to press: where it is, what it does, to which sender, and the words on it.
struct Spot {
    area: CGRect,
    press: Press,
    sender: usize,
    words: String,
    /// What helps most stands in the accent colour.
    main: bool,
}

#[derive(Default)]
pub struct State {
    senders: RefCell<Vec<Sender>>,
    /// Their addresses in the order on the screen. It stays while the person is here, so that nobody moves away under the pointer.
    order: RefCell<Vec<String>>,
    tab: Cell<Tab>,
    picked: RefCell<HashSet<String>>,
    /// Those that something was done with here. They stay where they are, also when they belong to another tab by now.
    stay: RefCell<HashSet<String>>,
    /// The sender that the keyboard is at, where a range of picked ones starts, and whether the keyboard brought us here.
    last: RefCell<Option<String>>,
    keyed: Cell<bool>,
    /// Where each sender starts and how high it is, in the order on the screen.
    rows: RefCell<Vec<(usize, f64, f64)>>,
    /// Whose mail the list showed when this was worked out.
    chosen: RefCell<Option<String>>,
    spots: RefCell<Vec<Spot>>,
    /// A turning wheel for each one that is being asked.
    wheels: RefCell<Vec<(String, Retained<NSProgressIndicator>)>>,
    touch: Touch,
    /// What the button went down on. The page may be another one when it comes up.
    held: RefCell<Option<(Press, String)>>,
}

thread_local! {
    static PAGE: RefCell<Option<(Retained<Bulk>, Retained<Subs>)>> = const { RefCell::new(None) };
    /// The tab to open when the page comes.
    static WANT: Cell<Option<Tab>> = const { Cell::new(None) };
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

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.ivars().touch.drag(self, self.at(event));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let (up, held) = (self.ivars().touch.up(self, self.at(event)), self.ivars().held.take());
            if let Some(n) = up && self.meant(n) == held {
                self.ivars().keyed.set(false);
                self.act(n, event.modifierFlags());
            }
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn takes_keys(&self) -> bool {
            true
        }

        #[unsafe(method(selectAll:))]
        fn select_all(&self, _sender: Option<&AnyObject>) {
            self.pick(self.shown());
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let shift = event.modifierFlags().contains(Held::Shift);
            let done = match event.keyCode() {
                125 => self.step(1, shift),
                126 => self.step(-1, shift),
                49 => self.at_key(Press::Pick),
                36 | 76 => self.at_key(Press::Row),
                53 if !self.ivars().picked.borrow().is_empty() => {
                    self.pick(vec![]);
                    true
                }
                53 if chosen().is_some() => {
                    with_window(|w| w.header.search(""));
                    true
                }
                _ => false,
            };
            if !done && !crate::keys::down(event) {
                // SAFETY: hands a key we do not use to the class above.
                let () = unsafe { msg_send![super(self), keyDown: event] };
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
            NSString::from_str(if self.picked().is_some() { "AXCheckBox" } else { "AXButton" })
        }

        #[unsafe(method_id(accessibilityValue))]
        fn value(&self) -> Option<Retained<AnyObject>> {
            self.picked().map(|on| NSNumber::new_bool(on).into())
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
                page.act(n, Held::empty());
            }
            there
        }
    }
);

impl Mark {
    /// For the ring in front of a sender: whether it is picked.
    fn picked(&self) -> Option<bool> {
        let page = &self.ivars().page;
        page.meant(self.ivars().n).filter(|(press, _)| *press == Press::Pick).map(|(_, who)| page.ivars().picked.borrow().contains(&who))
    }

    fn words(&self) -> Option<String> {
        let state = self.ivars().page.ivars();
        let (spots, senders) = (state.spots.borrow(), state.senders.borrow());
        let spot = spots.get(self.ivars().n)?;
        let one = senders.get(spot.sender)?;
        Some(match spot.press {
            Press::Row => format!("{}, {}, {}", name(one), one.address, facts(one, how(one))),
            Press::Pick => format!("Select {}", name(one)),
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

fn messages(n: u32) -> String {
    if n == 1 { "1 message".into() } else { format!("{} messages", count(n as usize)) }
}

fn count(n: usize) -> String {
    grouped(n as u64)
}

fn how(one: &Sender) -> How {
    match leaving::stage(&one.address, None) {
        Some(Stage::Waits) => How::Waits,
        Some(Stage::Asks) => How::Asks,
        Some(Stage::Reads) => How::Reads,
        _ if is_blocked(one) => How::Blocked,
        Some(Stage::Page(_, opened)) => How::Page(opened),
        Some(Stage::Failed(why)) => How::Failed(why),
        // Another account may still get its mail.
        Some(Stage::Left(mailed)) if leaving::took(&one.newest) => How::Left(mailed),
        // Every account that gets this mail has left.
        _ if one.newest.is_empty() => How::Gone,
        _ if one.fake => How::Fake,
        _ => How::Open,
    }
}

/// What helps to decide, or how far it is.
fn facts(one: &Sender, how: How) -> String {
    let now = when::now();
    match how {
        How::Waits if crate::is_offline() => return "Waits for the internet.".into(),
        How::Waits => return "Is asked next.".into(),
        How::Asks => return "Asking them to take you off their list\u{2026}".into(),
        How::Reads => return "Finishing on their page\u{2026}".into(),
        How::Left(false) => return "Unsubscribed. The last mail can take two weeks.".into(),
        How::Left(true) => return "Asked by mail to take you off their list. That can take two weeks.".into(),
        How::Page(false) => return "They take it only on their own page.".into(),
        How::Page(true) => return "Finish on their page in your browser, then say so here.".into(),
        How::Failed(why) => return format!("Still subscribed. {}", leaving::said(why)),
        How::Fake => return "Looks like a fake sender. Blocking tells them nothing.".into(),
        How::Blocked => return "Blocked. New mail goes to Trash.".into(),
        How::Gone => {
            let left = format!("Unsubscribed: {}.", when::in_mail(one.left, now));
            return match one.still {
                0 if now < one.left.saturating_add(PATIENCE) => format!("{left} The last mail can take two weeks."),
                0 => format!("{left} It has stopped."),
                still => format!("{left} Still writes: {} since.", count(still as usize)),
            };
        }
        How::Open => {}
    }
    let mut said = match one.lately {
        0 => format!("Last mail: {}.", when::in_mail(one.last, now)),
        n if is_quiet(one) => format!("{} in 90 days, marked as read for you.", messages(n)),
        n => format!("{} in 90 days, {} read.", messages(n), match one.read { 0 => "none".into(), read if read >= n => "all".into(), read => count(read as usize) }),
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

/// Buttons, with the words on each.
type Words = Vec<(Press, String)>;

/// The buttons beside a sender with the one that helps most at the right, and those that come when it is chosen.
fn buttons(one: &Sender, how: How, chosen: bool) -> (Words, Words) {
    let put = |press: Press, words: &str| Some((press, words.to_string()));
    let clean = (!one.inbox.is_empty()).then(|| (Press::Clean, format!("Archive {}", count(one.inbox.len()))));
    let (quiet, block) = (put(Press::Quiet, "Auto-Read"), put(Press::Block, "Block\u{2026}"));
    let (first, more) = match how {
        How::Waits | How::Asks | How::Reads => (vec![], vec![]),
        How::Open => (vec![quiet, put(Press::Leave, "Unsubscribe")], vec![clean, block]),
        How::Fake => (vec![block], vec![clean, put(Press::Leave, "Unsubscribe\u{2026}")]),
        How::Left(_) => (vec![clean], vec![block]),
        How::Page(false) => (vec![block, put(Press::Open, "Open Page")], vec![clean]),
        How::Page(true) => (vec![put(Press::Open, "Open Page"), put(Press::Finish, "Mark as Unsubscribed")], vec![clean, block]),
        How::Failed(_) => (vec![block, put(Press::Leave, "Try Again")], vec![clean, quiet]),
        How::Gone if one.still > 0 => (vec![put(Press::Leave, "Unsubscribe Again"), block], vec![clean]),
        How::Gone => (vec![clean], vec![block, put(Press::Leave, "Unsubscribe Again")]),
        How::Blocked => (vec![put(Press::Unblock, "Unblock")], vec![clean]),
    };
    let there = |all: Vec<Option<(Press, String)>>| all.into_iter().flatten().collect();
    (there(first), if chosen { there(more) } else { vec![] })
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
        tiles::show(self, ready, &|_| again, &[], &|area| self.noted(area), &|pen, dirty| self.paint(pen, dirty));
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

    /// Everybody on the screen, from the top to the bottom.
    fn shown(&self) -> Vec<String> {
        let senders = self.ivars().senders.borrow();
        self.ivars().rows.borrow().iter().map(|(n, ..)| senders[*n].address.clone()).collect()
    }

    /// Those that are picked, in the same order, with how it stands with each.
    fn chosen_ones(&self) -> Vec<(Sender, How)> {
        let (senders, picked) = (self.ivars().senders.borrow(), self.ivars().picked.borrow());
        self.ivars().rows.borrow().iter().map(|(n, ..)| &senders[*n]).filter(|one| picked.contains(&one.address)).map(|one| (one.clone(), how(one))).collect()
    }

    /// Works out where everything stands.
    fn place(&self) {
        let (state, wide, chosen) = (self.ivars(), self.frame().size.width, chosen());
        let senders = state.senders.borrow();
        let (tab, narrow) = (state.tab.get(), wide < NARROW);
        let hows: Vec<How> = senders.iter().map(how).collect();
        let (mut rows, mut spots, mut turning) = (vec![], vec![], vec![]);
        let mut y = TOP;
        {
            let (order, stay) = (state.order.borrow(), state.stay.borrow());
            let places: HashMap<&str, usize> = senders.iter().enumerate().map(|(n, one)| (one.address.as_str(), n)).collect();
            for n in order.iter().filter_map(|who| places.get(who.as_str()).copied()).filter(|n| tab.fits(&senders[*n], hows[*n]) || stay.contains(&senders[*n].address)) {
                let one = &senders[n];
                let (first, more) = buttons(one, hows[n], chosen.as_ref() == Some(&one.address));
                let (quiet, mut high) = (is_quiet(one), ROW);
                let mut put = |words: Vec<(Press, String)>, mut x: f64, y: f64, main: Option<usize>| {
                    for (at, (press, words)) in words.into_iter().enumerate() {
                        let area = rect(x, y, wide_of(press, &words, quiet), BUTTON);
                        x += area.size.width + GAP;
                        spots.push(Spot { area, press, sender: n, words, main: main == Some(at) });
                    }
                };
                let last = first.len().checked_sub(1);
                if narrow && !first.is_empty() {
                    put(first, TEXT, y + high - 6.0, last);
                    high += LINE - 6.0;
                } else {
                    let all: f64 = first.iter().map(|(press, words)| wide_of(*press, words, quiet) + GAP).sum();
                    put(first, wide - SIDE - all + GAP, y + (ROW - BUTTON) / 2.0, last);
                }
                if !more.is_empty() {
                    put(more, TEXT, y + high - 6.0, None);
                    high += LINE - 6.0;
                }
                // Easy to hit: all the room before the picture belongs to the ring.
                spots.push(Spot { area: rect(SIDE - 12.0, y, DISC - SIDE + 8.0, high), press: Press::Pick, sender: n, words: String::new(), main: false });
                spots.push(Spot { area: rect(SIDE - 12.0, y, wide - 2.0 * SIDE + 24.0, high), press: Press::Row, sender: n, words: String::new(), main: false });
                if matches!(hows[n], How::Asks | How::Reads) {
                    turning.push((one.address.clone(), rect(TEXT, y + 36.0, 16.0, 16.0)));
                }
                rows.push((n, y, high));
                y += high + 2.0;
            }
            state.picked.borrow_mut().retain(|who| rows.iter().any(|(n, ..)| senders[*n].address == *who));
        }
        let tabs = Tab::ALL.iter().map(|one| (*one, senders.iter().zip(&hows).filter(|(sender, how)| one.fits(sender, **how)).count()));
        let tabs = tabs.filter(|(one, count)| *count > 0 || *one == tab || matches!(one, Tab::All | Tab::Never | Tab::Gone)).collect();
        drop(senders);
        state.chosen.replace(chosen);
        state.rows.replace(rows);
        state.spots.replace(spots);
        self.turn_wheels(turning);
        let window = self.enclosingScrollView().map_or(0.0, |scroll| panes::seen(&scroll).height);
        self.setFrameSize(NSSize::new(wide, (y + 24.0).max(window)));
        self.setNeedsDisplay(true);
        self.tell(tabs);
    }

    /// One wheel for each of these. Those that turn already go on.
    fn turn_wheels(&self, turning: Vec<(String, NSRect)>) {
        let mut wheels = self.ivars().wheels.borrow_mut();
        wheels.retain(|(who, wheel)| {
            let stays = turning.iter().any(|(one, _)| one == who);
            if !stays {
                wheel.removeFromSuperview();
            }
            stays
        });
        for (who, area) in turning {
            if let Some((_, wheel)) = wheels.iter().find(|(one, _)| *one == who) {
                wheel.setFrame(area);
                continue;
            }
            let wheel = NSProgressIndicator::new(self.mtm());
            wheel.setStyle(NSProgressIndicatorStyle::Spinning);
            wheel.setControlSize(NSControlSize::Small);
            wheel.setFrame(area);
            // SAFETY: the method takes any sender.
            unsafe { wheel.startAnimation(None) };
            self.addSubview(&wheel);
            wheels.push((who, wheel));
        }
    }

    /// Brings the part that does not scroll up to date.
    fn tell(&self, tabs: Vec<(Tab, usize)>) {
        let Some(bulk) = PAGE.with_borrow(|page| page.as_ref().map(|(bulk, _)| bulk.clone())) else { return };
        let picked = self.chosen_ones();
        let of = |fits: &dyn Fn(&Sender, How) -> bool| picked.iter().filter(|(one, how)| fits(one, *how)).count();
        let news = leaving::news().map(|(round, over)| (round, over, crate::is_offline(), if over { self.left_here().1.len() } else { 0 }));
        bulk.tell(Now {
            tab: self.ivars().tab.get(),
            tabs,
            shown: self.ivars().rows.borrow().len(),
            picked: picked.len(),
            loud: of(&|one, how| can_be_quiet(how) && !is_quiet(one)),
            quiet: of(&|one, how| can_be_quiet(how) && is_quiet(one)),
            inbox: picked.iter().map(|(one, _)| one.inbox.len()).sum(),
            open: of(&|_, how| how != How::Blocked),
            blocked: of(&|_, how| how == How::Blocked),
            leave: of(&|_, how| can_be_left(how)),
            news,
        });
    }

    /// How many senders of the last round took it, and what they still have in the Inbox.
    fn left_here(&self) -> (usize, Vec<u32>) {
        let left = leaving::left();
        let mails = self.ivars().senders.borrow().iter().filter(|one| left.contains(&one.address)).flat_map(|one| one.inbox.clone()).collect();
        (left.len(), mails)
    }

    /// What is in `area`, for any thread to draw.
    fn noted(&self, area: CGRect) -> Option<tiles::Painter> {
        let kept = Pen::noted(|pen| self.paint(pen, area))?;
        Some(Arc::new(move |pen: &mut Pen, dirty| kept.draw(pen, dirty)))
    }

    fn paint(&self, pen: &Pen, dirty: CGRect) {
        let (state, wide) = (self.ivars(), self.frame().size.width);
        let (chosen, picked, last) = (state.chosen.borrow(), state.picked.borrow(), state.last.borrow());
        let (senders, spots, rows) = (state.senders.borrow(), state.spots.borrow(), state.rows.borrow());
        let (top, end) = (dirty.origin.y, dirty.origin.y + dirty.size.height);
        themed(|t| {
            pen.fill(dirty, &t.white);
            if rows.is_empty() {
                let words = state.tab.get().empty();
                for (n, line) in wrap(&t.side, words, (wide - 2.0 * SIDE).min(380.0)).iter().enumerate() {
                    pen.text(&t.side, &t.grey, line, (wide - t.side.width(line)) / 2.0, 72.0 + n as f64 * 20.0, 20.0, wide);
                }
            }
            for (n, y, _) in rows.iter().copied().filter(|(_, y, high)| y + high > top && *y < end) {
                let (one, how) = (&senders[n], how(&senders[n]));
                let all: Vec<(usize, &Spot)> = spots.iter().enumerate().filter(|(_, spot)| spot.sender == n).collect();
                let is_picked = picked.contains(&one.address);
                if let Some((n, row)) = all.iter().find(|(_, spot)| spot.press == Press::Row) {
                    if is_picked {
                        pen.round(row.area, 12.0, &t.selected);
                    } else if chosen.as_ref() == Some(&one.address) {
                        pen.round(row.area, 12.0, &t.idle);
                    }
                    state.touch.draw(pen, t, *n, row.area, 12.0);
                    if state.keyed.get() && last.as_ref() == Some(&one.address) {
                        pen.border(row.area, 12.0, &t.accent);
                    }
                }
                // The ring looks like the one of a mail in the list.
                let ring = rect(SIDE, y + 25.0, 18.0, 18.0);
                if is_picked {
                    pen.disc(ring, &t.accent);
                    pen.icon(&t.icons.check, SIDE + 3.0, y + 28.0, 12.0, &t.on_accent);
                } else {
                    all.iter().filter(|(_, spot)| spot.press == Press::Pick).for_each(|(n, _)| state.touch.draw(pen, t, *n, ring, 9.0));
                    pen.border(ring, 9.0, &t.grey);
                }
                let mut trusted = false;
                crate::with_mails(|mails| trusted = mails.known().doubt(&one.name, &one.address, false).is_none());
                if let Some(face) = crate::faces::face(&one.address, trusted) {
                    pen.face(&face, rect(DISC, y + 14.0, 40.0, 40.0), &t.line);
                } else {
                    let (letter, colors) = engine::names::picture(&one.name, &one.address);
                    pen.gradient(rect(DISC, y + 14.0, 40.0, 40.0), colors.0, (colors.1, 1.0), true, false, 1.0);
                    pen.text(&t.initial, &t.on_accent, &letter, DISC + 20.0 - t.initial.width(&letter) / 2.0, y + 14.0, 40.0, 40.0);
                }
                // The first button beside the words ends them.
                let is_button = |spot: &Spot| !matches!(spot.press, Press::Row | Press::Pick);
                let beside = all.iter().filter(|(_, spot)| is_button(spot) && spot.area.origin.y < y + ROW - BUTTON).map(|(_, spot)| spot.area.origin.x);
                let room = beside.fold(wide - SIDE, f64::min) - TEXT - 14.0;
                let used = pen.text(&t.strong, &t.text, name(one), TEXT, y + 14.0, 20.0, room);
                if !one.name.is_empty() && room - used > 60.0 {
                    pen.text(&t.note, &t.grey, &one.address, TEXT + used + 8.0, y + 14.0, 20.0, room - used - 8.0);
                }
                let ahead = match how {
                    How::Asks | How::Reads => 22.0,
                    How::Left(_) => {
                        pen.icon(&t.icons.check, TEXT, y + 37.0, 14.0, &t.accent);
                        19.0
                    }
                    _ => 0.0,
                };
                let warns = matches!(how, How::Fake | How::Failed(_)) || how == How::Gone && one.still > 0;
                pen.text(&t.note, if warns { &t.draft } else { &t.grey }, &facts(one, how), TEXT + ahead, y + 34.0, 20.0, room - ahead);
                for (n, spot) in all.iter().filter(|(_, spot)| is_button(spot)) {
                    let (area, on) = (spot.area, spot.press == Press::Quiet && is_quiet(one));
                    pen.round(area, BUTTON / 2.0, if on { &t.accent } else { &t.field });
                    state.touch.draw(pen, t, *n, area, BUTTON / 2.0);
                    let (color, mut x) = (if on { &t.on_accent } else if spot.main { &t.accent } else { &t.text }, area.origin.x + 13.0);
                    if on {
                        pen.icon(&t.icons.check, x - 2.0, area.origin.y + 7.0, 14.0, color);
                        x += 18.0;
                    }
                    pen.text(&t.label, color, &spot.words, x, area.origin.y, BUTTON, area.size.width);
                }
            }
        });
    }

    fn act(&self, n: usize, held: Held) {
        let Some((press, address)) = self.meant(n) else { return };
        let Some(one) = self.ivars().senders.borrow().iter().find(|one| one.address == address).cloned() else { return };
        let who = || vec![(address.clone(), name(&one).to_string())];
        match press {
            Press::Row | Press::Pick if held.contains(Held::Shift) => self.pick_to(&address),
            Press::Row if !held.contains(Held::Command) => {
                self.ivars().last.replace(Some(address.clone()));
                let text = if chosen().as_ref() == Some(&address) { String::new() } else { format!("from:{address}") };
                with_window(|w| w.header.search(&text));
                self.place();
                return fade(self);
            }
            Press::Row | Press::Pick => {
                self.ivars().last.replace(Some(address.clone()));
                let mut picked: Vec<String> = self.ivars().picked.borrow().iter().cloned().collect();
                match picked.iter().position(|one| *one == address) {
                    Some(at) => _ = picked.swap_remove(at),
                    None => picked.push(address),
                }
                return self.pick(picked);
            }
            _ => {}
        }
        self.keep(&[&one]);
        match press {
            Press::Quiet if is_quiet(&one) => deed::count_again(who()),
            Press::Quiet => deed::auto_read(who(), one.unread.clone()),
            Press::Leave => {
                let mails = mails_of(&one);
                let mut fake = one.fake;
                with_mails(|all| fake |= mails.iter().any(|mail| all.is_fake(*mail)));
                if fake { deed::ask_fake(name(&one), one.mail, mails) } else { leaving::start(&mails) }
            }
            Press::Clean => clean(name(&one), &one.inbox),
            Press::Block => deed::block(one.mail),
            Press::Unblock => unblock(&[&one]),
            Press::Open => leaving::open(&one.address, None),
            Press::Finish => leaving::finish(&one.address, None),
            Press::Row | Press::Pick => {}
        }
    }

    /// Whatever is done with these now, they stay where they are until the person goes to another tab.
    fn keep(&self, senders: &[&Sender]) {
        self.ivars().stay.borrow_mut().extend(senders.iter().map(|one| one.address.clone()));
    }

    /// Exactly these are picked from now on.
    fn pick(&self, who: Vec<String>) {
        self.ivars().picked.replace(who.into_iter().collect());
        self.place();
        at_once(self);
    }

    /// Picks everybody from the last one to this one as well.
    fn pick_to(&self, address: &str) {
        let shown = self.shown();
        let last = self.ivars().last.replace(Some(address.to_string()));
        let at = |who: &str| shown.iter().position(|one| one == who);
        let Some(to) = at(address) else { return };
        let from = last.and_then(|last| at(&last)).unwrap_or(to);
        let all = self.ivars().picked.borrow().iter().cloned().chain(shown[from.min(to)..=from.max(to)].iter().cloned()).collect();
        self.pick(all);
    }

    /// The arrows go from one sender to the next, and with Shift they pick on the way.
    fn step(&self, by: isize, picks: bool) -> bool {
        let shown = self.shown();
        let at = self.ivars().last.borrow().as_ref().and_then(|last| shown.iter().position(|one| one == last));
        let Some(end) = shown.len().checked_sub(1) else { return false };
        let to = at.map_or(0, |at| at.saturating_add_signed(by).min(end));
        self.ivars().keyed.set(true);
        if picks {
            self.pick_to(&shown[to]);
        } else {
            self.ivars().last.replace(Some(shown[to].clone()));
        }
        let (_, y, high) = self.ivars().rows.borrow()[to];
        self.scrollRectToVisible(rect(0.0, y - 8.0, 10.0, high + 16.0));
        at_once(self);
        true
    }

    /// Does this with the sender that the arrows are at.
    fn at_key(&self, press: Press) -> bool {
        let last = self.ivars().last.borrow().clone();
        let n = (0..self.ivars().spots.borrow().len()).find(|n| self.meant(*n).is_some_and(|(one, who)| one == press && Some(who) == last));
        n.into_iter().for_each(|n| self.act(n, Held::empty()));
        n.is_some()
    }

    /// Shows another tab, from its top.
    pub fn turn(&self, tab: Tab) {
        let state = self.ivars();
        state.tab.set(tab);
        state.stay.borrow_mut().clear();
        state.picked.borrow_mut().clear();
        state.last.take();
        self.place();
        self.scrollPoint(NSPoint::new(0.0, 0.0));
        fade(self);
    }

    pub fn pick_all(&self) {
        let shown = self.shown();
        self.pick(if self.ivars().picked.borrow().len() == shown.len() { vec![] } else { shown });
    }

    /// Asks once, because nobody can take it back. Those that seem to be false ones are left out and stay picked, so that they can be blocked.
    pub fn leave_picked(&self) {
        let (ones, fakes): (Vec<_>, Vec<_>) = self.chosen_ones().into_iter().filter(|(_, how)| can_be_left(*how) || *how == How::Fake).partition(|(_, how)| *how != How::Fake);
        if ones.is_empty() {
            return;
        }
        let (count, left_out) = (ones.len(), fakes.len());
        let go = move || {
            let (ones, fakes) = (ones.clone(), fakes.clone());
            with_page(move |page| {
                page.keep(&ones.iter().map(|(one, _)| one).collect::<Vec<_>>());
                page.ivars().picked.replace(fakes.iter().map(|(one, _)| one.address.clone()).collect());
                leaving::start(&ones.iter().flat_map(|(one, _)| mails_of(one)).collect::<Vec<_>>());
            });
        };
        leaving::ask_first(count, left_out, go);
    }

    pub fn block_picked(&self) {
        let ones: Vec<Sender> = self.chosen_ones().into_iter().filter(|(_, how)| *how != How::Blocked).map(|(one, _)| one).collect();
        self.keep(&ones.iter().collect::<Vec<_>>());
        if let [one] = &ones[..] { deed::block(one.mail) } else { deed::block_all(ones.into_iter().map(|one| one.address).collect()) }
    }

    pub fn unblock_picked(&self) {
        let ones = self.chosen_ones();
        let ones: Vec<&Sender> = ones.iter().filter(|(_, how)| *how == How::Blocked).map(|(one, _)| one).collect();
        self.keep(&ones);
        unblock(&ones);
    }

    pub fn clean_picked(&self) {
        let ones: Vec<Sender> = self.chosen_ones().into_iter().map(|(one, _)| one).filter(|one| !one.inbox.is_empty()).collect();
        self.keep(&ones.iter().collect::<Vec<_>>());
        let from = if let [one] = &ones[..] { name(one).to_string() } else { leaving::many(ones.len()) };
        clean(&from, &ones.iter().flat_map(|one| one.inbox.clone()).collect::<Vec<_>>());
    }

    /// Takes the mail of those that were left in the last round out of the Inbox.
    pub fn clean_left(&self) {
        let (count, mails) = self.left_here();
        clean(&leaving::many(count), &mails);
    }

    pub fn quiet_picked(&self) {
        let all: Vec<Sender> = self.chosen_ones().into_iter().filter(|(_, how)| can_be_quiet(*how)).map(|(one, _)| one).collect();
        self.keep(&all.iter().collect::<Vec<_>>());
        let who = |ones: &[&Sender]| ones.iter().map(|one| (one.address.clone(), name(one).to_string())).collect();
        let loud: Vec<&Sender> = all.iter().filter(|one| !is_quiet(one)).collect();
        if loud.is_empty() {
            deed::count_again(who(&all.iter().collect::<Vec<_>>()));
        } else {
            deed::auto_read(who(&loud), loud.iter().flat_map(|one| one.unread.clone()).collect());
        }
    }
}

fn can_be_left(how: How) -> bool {
    matches!(how, How::Open | How::Failed(_) | How::Gone)
}

fn can_be_quiet(how: How) -> bool {
    matches!(how, How::Open | How::Failed(_) | How::Page(_))
}

/// The mails that say how to leave a sender: one for each account that still gets its mail, or the newest one to ask it again.
fn mails_of(one: &Sender) -> Vec<u32> {
    if one.newest.is_empty() { vec![one.mail] } else { one.newest.clone() }
}

/// Takes back the block of these, also where it was made for the whole domain.
fn unblock(senders: &[&Sender]) {
    let rules: Vec<String> = settings::with(|settings| settings.blocked.iter().map(|(who, _)| who.clone()).filter(|who| senders.iter().any(|one| engine::worker::fits(who, &one.address))).collect());
    deed::unblock(&rules);
    let from = if let [one] = senders { name(one).to_string() } else { leaving::many(senders.len()) };
    let wide = rules.iter().any(|rule| rule.starts_with('@'));
    let words = if wide { format!("Unblocked {from} and everybody else at the same domain") } else { format!("Unblocked {from}") };
    toast::show(&words, Some(("Undo", Box::new(move || deed::block_these(rules.clone())))), 5.0);
}

/// Takes these mails out of the Inbox, and no other mail of the same conversations.
pub fn clean(name: &str, mails: &[u32]) {
    let all = mails.to_vec();
    with_mails(|mails| mails.tell(Event::Act(all, Action::Archive)));
    let what = if mails.len() == 1 { "1 message".into() } else { format!("{} messages", count(mails.len())) };
    toast::show(&format!("Archived {what} from {name}"), Some(("Undo", Box::new(|| with_mails(|mails| mails.tell(Event::Undo))))), 5.0);
}

pub fn with_page(act: impl FnOnce(&Subs)) {
    let page = PAGE.with_borrow(|page| page.as_ref().map(|(_, page)| page.clone()));
    page.iter().for_each(|page| page.ivars().keyed.set(false));
    if let Some(page) = page {
        act(&page);
    }
}

/// Whether the person sees the page now.
pub fn is_shown() -> bool {
    PAGE.with_borrow(|page| page.as_ref().is_some_and(|(bulk, _)| !bulk.isHidden()))
}

/// Moves the page by one window full.
pub fn turn(by: isize) {
    PAGE.with_borrow(|page| if let Some((_, page)) = page { crate::keys::turn(page, by) });
}

/// The page shows this tab when it comes.
pub fn want(tab: Tab) {
    WANT.set(Some(tab));
}

/// The engine worked out who writes.
pub fn told(senders: Vec<Sender>) {
    let Some(page) = PAGE.with_borrow(|page| page.as_ref().map(|(_, page)| page.clone())) else { return };
    let state = page.ivars();
    {
        // Whoever is new comes in after the one that it follows. Everybody else stays where they are.
        let mut order = state.order.borrow_mut();
        let there: HashSet<String> = order.iter().cloned().collect();
        if there.is_empty() {
            order.extend(senders.iter().map(|one| one.address.clone()));
        } else {
            for (n, one) in senders.iter().enumerate().filter(|(_, one)| !there.contains(&one.address)) {
                let before = n.checked_sub(1).map(|n| &senders[n].address);
                let at = before.and_then(|before| order.iter().position(|who| who == before)).map_or(0, |at| at + 1);
                order.insert(at, one.address.clone());
            }
        }
    }
    let first = state.senders.replace(senders).is_empty();
    page.place();
    if !first {
        fade(&page);
    }
    settle();
}

/// A setting that the page shows is another one now.
pub fn renew() {
    if PAGE.with_borrow(Option::is_some) {
        with_mails(|mails| mails.watch_senders(true));
        moved();
    }
}

/// Somebody who is being left is further than before.
pub fn moved() {
    let page = PAGE.with_borrow(|page| page.as_ref().map(|(_, page)| page.clone()));
    if let Some(page) = page {
        page.place();
        fade(&page);
    }
}

/// The person wants the interface larger or smaller.
pub fn enlarge() {
    PAGE.with_borrow(|page| page.as_ref().and_then(|(_, page)| page.enclosingScrollView()).inspect(|scroll| panes::enlarge(scroll)));
}

/// The page, if it stands beside the list or over it.
pub fn view() -> Option<Retained<NSView>> {
    PAGE.with_borrow(|page| page.as_ref().map(|(bulk, _)| Retained::into_super(bulk.clone())))
}

/// Whether the page lies where a mail does.
pub fn shows() -> bool {
    PAGE.with_borrow(|page| page.as_ref().is_some_and(|(bulk, _)| !bulk.isHidden()))
}

/// Brings the page, or takes it away, after the place, the open mail or what is picked became another one.
pub fn settle() {
    bring();
    with_window(|w| w.veil());
}

fn bring() {
    let mut now = None;
    with_window(|w| now = Some((w.place().folder == Folder::Subscriptions, w.reader.is_free(), w.reader.scroll.clone(), w.list.clone())));
    let Some((here, free, under, list)) = now else { return };
    let has_keys = |view: &NSView| view.window().and_then(|window| window.firstResponder()).is_some_and(|one| std::ptr::eq(Retained::as_ptr(&one).cast::<()>(), (view as *const NSView).cast()));
    let give_keys = |view: &NSView| view.window().into_iter().for_each(|window| _ = window.makeFirstResponder(Some(view)));
    if !here {
        if let Some((bulk, page)) = PAGE.take() {
            if has_keys(&page) {
                give_keys(&list);
            }
            bulk.removeFromSuperview();
            leaving::seen();
            with_window(|w| w.panes.dress());
            with_mails(|mails| mails.watch_senders(false));
        }
        return;
    }
    if PAGE.with_borrow(Option::is_none) {
        // SAFETY: the pane has been in its window since it was made.
        let Some(root) = (unsafe { under.superview() }) else { return };
        let (scroll, page) = Subs::new(under.mtm(), under.frame());
        panes::enlarge(&scroll);
        let bulk = Bulk::new(under.mtm(), under.frame(), scroll);
        // Until somebody is there to show, the list says what is going on.
        bulk.setHidden(true);
        root.addSubview_positioned_relativeTo(&bulk, NSWindowOrderingMode::Above, Some(&under));
        PAGE.set(Some((bulk, page.clone())));
        page.place();
        with_mails(|mails| mails.watch_senders(true));
    }
    let Some((bulk, page)) = PAGE.with_borrow(Clone::clone) else { return };
    if let Some(tab) = WANT.take() {
        page.turn(tab);
    }
    // Without anybody to show, the list says so. Where the page lies over the list, a search shows what it found.
    let mut searches = false;
    with_window(|w| searches = panes::kind() == panes::Kind::Off && !w.header.typed().trim().is_empty());
    let hidden = !free || searches || page.ivars().senders.borrow().is_empty();
    if bulk.isHidden() != hidden {
        bulk.setHidden(hidden);
        with_window(|w| w.panes.dress());
        // The keys go where the eyes are, unless the person is typing.
        if hidden && has_keys(&page) {
            give_keys(&list);
        } else if !hidden && has_keys(&list) {
            give_keys(&page);
        }
    }
    // Another sender may be the chosen one, because the person typed something else.
    if !hidden && *page.ivars().chosen.borrow() != chosen() {
        page.place();
    }
}

/// Pictures of some senders came.
pub fn faced() {
    with_page(|page| page.setNeedsDisplay(true));
}

/// For trials: where the first button with these words is in the window, or the first sender without any, while the page is on the screen.
pub fn find(words: &str) -> Option<NSPoint> {
    spot(|spot, _| if words.is_empty() { spot.press == Press::Row } else { spot.words.starts_with(words) })
}

/// The same for the first button that has something to mark as read.
pub fn unread() -> Option<NSPoint> {
    spot(|spot, one| spot.press == Press::Quiet && !one.unread.is_empty())
}

/// How many are picked.
pub fn picked() -> usize {
    PAGE.with_borrow(|page| page.as_ref().map_or(0, |(_, page)| page.ivars().picked.borrow().len()))
}

/// The ring of the sender in this row.
pub fn ring(row: usize) -> Option<NSPoint> {
    let (_, page) = PAGE.with_borrow(Clone::clone)?;
    let n = page.ivars().rows.borrow().get(row)?.0;
    let who = page.ivars().senders.borrow().get(n)?.address.clone();
    spot(|spot, one| spot.press == Press::Pick && one.address == who)
}

fn spot(fits: impl Fn(&Spot, &Sender) -> bool) -> Option<NSPoint> {
    let (bulk, page) = PAGE.with_borrow(Clone::clone).filter(|(bulk, _)| !bulk.isHidden())?;
    let senders = page.ivars().senders.borrow();
    let area = page.ivars().spots.borrow().iter().find(|spot| senders.get(spot.sender).is_some_and(|one| fits(spot, one))).map(|spot| spot.area)?;
    // What is scrolled out of sight cannot be pressed.
    let seen = page.visibleRect();
    let at = NSPoint::new(area.origin.x + area.size.width / 2.0, area.origin.y + area.size.height / 2.0);
    (at.y > seen.origin.y && at.y < seen.origin.y + seen.size.height && !bulk.isHidden()).then(|| page.convertPoint_toView(at, None))
}

/// A button over the senders, by the words on it.
pub fn above(words: &str) -> Option<NSPoint> {
    let (bulk, _) = PAGE.with_borrow(Clone::clone).filter(|(bulk, _)| !bulk.isHidden())?;
    let button = bulk.find(words)?;
    let size = button.bounds().size;
    Some(button.convertPoint_toView(NSPoint::new(size.width / 2.0, size.height / 2.0), None))
}
