//! The column on the left: the places of all accounts together, and under them every account. Only Unread has a number beside it.
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::sync::Arc;

use engine::changes::Action;
use engine::index::DRAFT;
use engine::place::Folder;
use engine::store::Account;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSDragOperation, NSDraggingInfo, NSEvent, NSMenu, NSMenuItem, NSScrollView, NSScrollerStyle, NSView};
use objc2_foundation::{NSArray, NSRect, NSSize, NSString};

use crate::deed::{self, Deed};
use crate::draw::{Pen, Worn, rect};
use crate::faces::Face;
use crate::fold::{Lines, Slip};
use crate::mails::{Place, START, Unread};
use crate::settings;
use crate::tiles::{self, Painter};
use crate::touch::{Behind, Touch, at_once, fade, is_still};

pub const WIDTH: f64 = 232.0;
const ROW: f64 = 32.0;
/// Where the rows start, and where the heading over the accounts stands.
const ALL: f64 = 4.0;
/// So wide at the right edge of an account is what only opens and closes it.
const ARROW: f64 = 40.0;
const HEADING: f64 = ALL + ROW * (1 + Folder::GATHERED.len()) as f64 + 14.0;

#[derive(Default)]
pub struct PlacesState {
    touch: Touch,
    /// The account that shows its folders.
    open: Cell<Option<u16>>,
    chosen: Cell<Option<Place>>,
    counts: RefCell<Unread>,
    /// What is on the screen now.
    drawn: RefCell<Option<Arc<Look>>>,
    /// The folders that come out from under their account, or go back.
    lines: Lines,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailPlaces"]
    #[ivars = PlacesState]
    pub struct Places;

    impl Places {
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
            self.show();
        }

        /// The rows reach from edge to edge, so they are drawn again when somebody drags the column wider or narrower.
        #[unsafe(method(setFrameSize:))]
        fn set_size(&self, size: NSSize) {
            let was = self.frame().size.width;
            // SAFETY: the method of the class above takes the same size.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            if was != size.width {
                self.setNeedsDisplay(true);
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

        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        /// As in every list of macOS the choice is made when the button goes down.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let at = self.at(event);
            self.ivars().touch.down(self, at);
            let Some((item, _)) = at.and_then(|n| self.rows().into_iter().nth(n)) else { return };
            match item {
                Item::Account(account) if self.convertPoint_fromView(event.locationInWindow(), None).x > self.bounds().size.width - ARROW => self.unfold(account),
                _ => self.choose(item.place()),
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            self.ivars().touch.down(self, None);
        }

        /// What can be done with an account or with one of its labels.
        #[unsafe(method_id(menuForEvent:))]
        fn menu_for(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
            self.menu_at(event)
        }

        #[unsafe(method(readPlace:))]
        fn read_place(&self, item: &NSMenuItem) {
            if let Some((item, _)) = self.rows().into_iter().nth(item.tag() as usize) {
                crate::read_all(item.place());
            }
        }

        #[unsafe(method(openAtGmail:))]
        fn open_at_gmail(&self, item: &NSMenuItem) {
            let (Some((account, _)), Some((row, _))) = (named(item), self.rows().into_iter().nth(item.tag() as usize)) else { return };
            let mut address = String::new();
            crate::with_mails(|mails| address = mails.accounts.borrow().iter().find(|own| own.id == account).map(|own| own.address.clone()).unwrap_or_default());
            let folder = if row.place().folder == Folder::Spam { "spam" } else { "trash" };
            let page = NSString::from_str(&format!("https://mail.google.com/mail/?authuser={address}#{folder}"));
            if let Some(page) = objc2_foundation::NSURL::URLWithString(&page) {
                objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&page);
            }
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Retained<NSString> {
            NSString::from_str("AXList")
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str("Mailboxes"))
        }

        /// One for each line, because the lines are drawn and are no views.
        #[unsafe(method_id(accessibilityChildren))]
        fn children(&self) -> Option<Retained<NSArray>> {
            let marks: Vec<Retained<objc2::runtime::AnyObject>> = (0..self.rows().len()).map(|n| Mark::new(self, n).into()).collect();
            Some(NSArray::from_retained_slice(&marks))
        }

        #[unsafe(method(newLabel:))]
        fn new_label(&self, item: &NSMenuItem) {
            if let Some((account, _)) = named(item) {
                make_label(account);
            }
        }

        #[unsafe(method(editLabel:))]
        fn edit_label(&self, item: &NSMenuItem) {
            if let Some((account, label)) = named(item) {
                rename_label(account, label);
            }
        }

        #[unsafe(method(deleteLabel:))]
        fn delete_label(&self, item: &NSMenuItem) {
            if let Some((account, label)) = named(item) {
                delete_label(account, label);
            }
        }

        #[unsafe(method(showAccount:))]
        fn show_account(&self, item: &NSMenuItem) {
            if let Some((account, _)) = named(item) {
                crate::prefs::open(crate::prefs::Tab::Accounts, Some(account));
            }
        }

        #[unsafe(method(draggingEntered:))]
        fn drag_entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.dragged(info)
        }

        #[unsafe(method(draggingUpdated:))]
        fn drag_moved(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.dragged(info)
        }

        #[unsafe(method(draggingExited:))]
        fn drag_left(&self, _info: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            self.ivars().touch.over(self, None);
        }

        #[unsafe(method(performDragOperation:))]
        fn dropped(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            self.ivars().touch.over(self, None);
            let target = self.target(info);
            let any = target.is_some();
            match target {
                Some((mails, _, Drop::Do(action))) => deed::act(&mails, action),
                Some((mails, _, Drop::Snooze)) => deed::run(Deed::Snooze, &mails),
                None => {}
            }
            any
        }
    }
);

/// What letting go of conversations on a place does with them.
enum Drop {
    Do(Action),
    Snooze,
}

fn named(item: &NSMenuItem) -> Option<(u16, u32)> {
    let about = item.representedObject()?.downcast::<NSString>().ok()?.to_string();
    let (account, label) = about.split_once(' ')?;
    Some((account.parse().ok()?, label.parse().ok()?))
}

/// Gmail's name for a label and the one that people see.
fn label(account: u16, number: u32) -> Option<(String, String)> {
    let mut found = None;
    crate::with_mails(|mails| found = mails.labels(account).into_iter().find(|label| label.0 == number).map(|label| (label.1, label.2)));
    found
}

pub fn make_label(account: u16) {
    crate::prompt("New Label", "", "Create", move |name| crate::with_mails(|mails| mails.tell(Event::Label(account, None, Some(name)))));
}

pub fn rename_label(account: u16, number: u32) {
    let Some((gmail, name)) = label(account, number) else { return };
    let old = name.clone();
    crate::prompt("Rename Label", &name, "Rename", move |name| if name != old {
        crate::with_mails(|mails| mails.tell(Event::Label(account, Some(gmail.clone()), Some(name))));
    });
}

pub fn delete_label(account: u16, number: u32) {
    let Some((gmail, name)) = label(account, number) else { return };
    let text = "The label comes off all its messages, on this Mac and everywhere else. The messages themselves stay. This cannot be undone.";
    crate::ask(&format!("Delete the label \u{201c}{name}\u{201d}?"), text, &["Delete".into()], move |_| {
        crate::with_window(|w| if w.place().folder == Folder::Label(number) { w.places.choose(Place { account: Some(account), folder: Folder::Inbox }) });
        crate::with_mails(|mails| mails.tell(Event::Label(account, Some(gmail.clone()), None)));
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Item {
    All,
    Account(u16),
    Folder(Option<u16>, Folder),
}

impl Item {
    fn place(&self) -> Place {
        match *self {
            Self::All => START,
            Self::Account(n) => Place { account: Some(n), folder: Folder::Inbox },
            Self::Folder(account, folder) => Place { account, folder },
        }
    }
}

/// A line of the sidebar for VoiceOver.
pub struct MarkState {
    places: Retained<Places>,
    n: usize,
}

define_class!(
    // SAFETY: NSAccessibilityElement may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(objc2_app_kit::NSAccessibilityElement))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailPlaceMark"]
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

        #[unsafe(method(isAccessibilitySelected))]
        fn is_selected(&self) -> bool {
            let state = self.ivars();
            state.places.rows().get(state.n).is_some_and(|(item, _)| Some(item.place()) == state.places.ivars().chosen.get())
        }

        #[unsafe(method(accessibilityFrame))]
        fn frame(&self) -> NSRect {
            let state = self.ivars();
            let y = state.places.rows().get(state.n).map_or(0.0, |(_, y)| *y);
            let area = state.places.convertRect_toView(rect(0.0, y, state.places.bounds().size.width, ROW), None);
            state.places.window().map_or(area, |window| window.convertRectToScreen(area))
        }

        #[unsafe(method_id(accessibilityParent))]
        fn parent(&self) -> Option<Retained<objc2::runtime::AnyObject>> {
            Some(self.ivars().places.clone().into())
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            let state = self.ivars();
            let item = state.places.rows().into_iter().nth(state.n);
            item.inspect(|(item, _)| state.places.choose(item.place())).is_some()
        }
    }
);

impl Mark {
    fn words(&self) -> Option<String> {
        let state = self.ivars();
        let (item, _) = state.places.rows().into_iter().nth(state.n)?;
        let mut name = String::new();
        crate::with_mails(|mails| name = match item {
            Item::Account(account) => mails.accounts.borrow().iter().find(|own| own.id == account).map(|own| own.name.clone()).unwrap_or_default(),
            _ => mails.title(item.place()),
        });
        Some(match state.places.number(item.place()) {
            Some(n) if n > 0 => format!("{name}, {n}"),
            _ => name,
        })
    }

    fn new(places: &Places, n: usize) -> Retained<Self> {
        let this = Self::alloc(places.mtm()).set_ivars(MarkState { places: places.retain(), n });
        // SAFETY: the usual way to make an object.
        unsafe { msg_send![super(this), init] }
    }
}

/// For trials: the Inbox of the first account.
pub fn first() -> Place {
    let mut account = None;
    crate::with_mails(|mails| account = mails.accounts.borrow().first().map(|own| own.id));
    Place { account, ..START }
}

impl Places {
    fn at(&self, event: &NSEvent) -> Option<usize> {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        self.rows().iter().position(|(_, y)| (*y..y + ROW).contains(&at.y))
    }

    /// The places in a view that scrolls. macOS puts the material of a sidebar behind them.
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> (Retained<NSScrollView>, Retained<Self>) {
        let this = Self::alloc(mtm).set_ivars(PlacesState { chosen: Cell::new(Some(START)), ..PlacesState::default() });
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, frame.size.width, ROW)] };
        Touch::watch(&this, false);
        this.registerForDraggedTypes(&NSArray::from_retained_slice(&[NSString::from_str(crate::list::DRAG)]));
        this.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        this.fit();
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setHasVerticalScroller(true);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&this));
        (scroll, this)
    }

    fn menu_at(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
        let n = self.at(event)?;
        let (item, _) = self.rows().into_iter().nth(n)?;
        let (mut names, label) = (vec![], if let Item::Folder(_, Folder::Label(label)) = item { Some(label) } else { None });
        let place = item.place();
        if place.folder != Folder::Drafts {
            names.push(("Mark All as Read\u{2026}", sel!(readPlace:)));
        }
        let mut only = None;
        crate::with_mails(|mails| if let [own] = &**mails.accounts.borrow() { only = Some(own.id) });
        let account = place.account.or(only);
        // Gmail lets no app delete mail for good, so that is done on its own page.
        if matches!(place.folder, Folder::Trash | Folder::Spam) && account.is_some() && crate::is_gmail(account) {
            names.push(("Empty in Gmail\u{2026}", sel!(openAtGmail:)));
        }
        match item {
            Item::Account(_) | Item::Folder(Some(_), Folder::Inbox) => names.extend([("New Label\u{2026}", sel!(newLabel:)), ("Account Settings\u{2026}", sel!(showAccount:))]),
            Item::Folder(Some(_), Folder::Label(_)) => {
                names.extend([("New Label\u{2026}", sel!(newLabel:)), ("Rename Label\u{2026}", sel!(editLabel:)), ("Delete Label\u{2026}", sel!(deleteLabel:))]);
            }
            _ => {}
        }
        if names.is_empty() {
            return None;
        }
        let (account, menu) = (account.unwrap_or(0), NSMenu::new(self.mtm()));
        for (name, action) in names {
            // What changes the mail stands apart from what changes the labels and the account.
            if name.starts_with("New Label") && menu.numberOfItems() > 0 {
                menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
            }
            // SAFETY: the methods exist in this class and take the item, and any object may be kept with one.
            unsafe {
                let item = NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(self.mtm()), &NSString::from_str(name), Some(action), &NSString::new());
                item.setTarget(Some(self));
                item.setTag(n as isize);
                item.setRepresentedObject(Some(&NSString::from_str(&format!("{account} {}", label.unwrap_or(0)))));
                menu.addItem(&item);
            }
        }
        Some(menu)
    }

    /// The conversations over a place, its line, and what letting go does. `None` where nothing would happen.
    fn target(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> Option<(Vec<u32>, usize, Drop)> {
        let named = info.draggingPasteboard().stringForType(&NSString::from_str(crate::list::DRAG))?.to_string();
        let mails: Vec<u32> = named.split(',').filter_map(|mail| mail.parse().ok()).collect();
        let at = self.convertPoint_fromView(info.draggingLocation(), None);
        let (n, (item, _)) = self.rows().into_iter().enumerate().find(|(_, (_, y))| (*y..y + ROW).contains(&at.y))?;
        let mut account = None;
        let mut drafts = false;
        crate::with_mails(|all| {
            let (_, flags, own) = all.flags(&mails);
            (account, drafts) = (own, flags & DRAFT != 0);
        });
        let place = item.place();
        if drafts && place.folder != Folder::Trash {
            return None;
        }
        // A mail cannot change its account.
        if place.account.is_some() && place.account != account {
            return None;
        }
        let mut open = START;
        crate::with_window(|w| open = w.place());
        if open == place {
            return None;
        }
        let from = if let Folder::Label(label) = open.folder { Some(label) } else { None };
        let drop = match place.folder {
            Folder::Inbox => Drop::Do(Action::Inbox),
            Folder::Unread => Drop::Do(Action::Unread),
            Folder::Flagged => Drop::Do(Action::Flag),
            Folder::Pinned => Drop::Do(Action::Pin),
            Folder::Spam => Drop::Do(Action::Spam),
            Folder::Trash => Drop::Do(Action::Trash),
            Folder::Snoozed => Drop::Snooze,
            Folder::Label(label) => Drop::Do(Action::Move(label, from)),
            Folder::Today | Folder::Drafts | Folder::Sent | Folder::Subscriptions => return None,
        };
        Some((mails, n, drop))
    }

    fn dragged(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
        let target = self.target(info).map(|(_, n, _)| n);
        self.ivars().touch.over(self, target);
        if target.is_some() { NSDragOperation::Move } else { NSDragOperation::None }
    }

    /// Goes to the place above or below.
    pub fn step(&self, by: isize) {
        let places: Vec<Place> = self.rows().iter().filter(|(item, _)| !matches!(item, Item::Folder(Some(_), Folder::Inbox))).map(|(item, _)| item.place()).collect();
        let now = self.ivars().chosen.get().and_then(|now| places.iter().position(|place| *place == now)).unwrap_or(0);
        let next = now.saturating_add_signed(by).min(places.len() - 1);
        if next != now {
            self.choose(places[next]);
            if let Some((_, y)) = self.rows().iter().find(|(item, _)| item.place() == places[next]) {
                self.scrollRectToVisible(rect(0.0, *y, 1.0, ROW));
            }
        }
    }

    /// Every line and where it starts.
    fn rows(&self) -> Vec<(Item, f64)> {
        let mut rows = vec![(Item::All, ALL)];
        rows.extend((1..).zip(Folder::GATHERED).map(|(n, folder)| (Item::Folder(None, folder), ALL + ROW * f64::from(n))));
        let mut y = HEADING + 20.0;
        let mut add = |item| {
            rows.push((item, y));
            y += ROW;
        };
        crate::with_mails(|mails| {
            for account in mails.accounts.borrow().iter() {
                add(Item::Account(account.id));
                if self.ivars().open.get() == Some(account.id) {
                    Folder::LISTED.into_iter().for_each(|folder| add(Item::Folder(Some(account.id), folder)));
                    // Names with a slash are labels inside labels, and come in the order of the alphabet.
                    mails.labels(account.id).into_iter().filter(|label| !settings::with(|settings| settings.hidden_labels.contains(&(account.address.clone(), label.1.clone()))))
                        .for_each(|label| add(Item::Folder(Some(account.id), Folder::Label(label.0))));
                }
            }
        });
        rows
    }

    /// For trials: how many folders of the open account there are, when every line of the sidebar is on the screen.
    pub fn unfolded(&self) -> Option<usize> {
        let rows = self.rows();
        rows.iter().all(|(_, y)| tiles::covers(self, y + ROW / 2.0)).then(|| rows.iter().filter(|(item, _)| matches!(item, Item::Folder(Some(_), _))).count())
    }

    pub fn fit(&self) {
        let end = self.rows().last().map_or(0.0, |(_, y)| y + ROW + 10.0);
        self.setFrameSize(NSSize::new(self.frame().size.width, end));
        self.setNeedsDisplay(true);
    }

    /// Draws every line that is another one now.
    fn show(&self) {
        let mut look = None;
        crate::with_mails(|mails| look = Some(Arc::new(self.look(&mails.accounts.borrow()))));
        let Some(look) = look else { return };
        let was = self.ivars().drawn.replace(Some(look.clone()));
        let again = |area: Range<f64>| was.as_ref().is_none_or(|was| look.differs(was, &area));
        let other = look.clone();
        let painter: Painter = Arc::new(move |pen: &mut Pen, dirty| other.draw(pen, dirty));
        tiles::show(self, self.bounds(), &again, &[(0.0..f64::INFINITY, painter)], &|_| None, &|pen, dirty| look.draw(pen, dirty));
        self.ivars().lines.drawn(self);
    }

    /// Shows the folders of an account or puts them away. What is open beside the sidebar stays.
    fn unfold(&self, account: u16) {
        self.open(if self.ivars().open.get() == Some(account) { None } else { Some(account) });
    }

    /// The folders of this account come out from under its line and push the accounts below along. The ones of another account go back at the same time.
    fn open(&self, account: Option<u16>) {
        let (state, wide) = (self.ivars(), self.bounds().size.width);
        state.lines.stop(self);
        let was = self.rows();
        let folders = |rows: &[(Item, f64)]| {
            let mut own = rows.iter().filter_map(|(item, y)| if let Item::Folder(Some(account), _) = item { Some((*account, *y)) } else { None });
            let (account, top) = own.next()?;
            Some((account, top, own.last().map_or(top, |(_, y)| y) + ROW - top))
        };
        let picture = |top: f64, high: f64| tiles::still(self, rect(0.0, top, wide, high));
        let away = folders(&was).filter(|_| !is_still()).map(|(account, top, high)| (account, top, high, picture(top, high)));
        state.open.set(account);
        at_once(self);
        self.fit();
        if is_still() {
            return;
        }
        // The new lines are needed now, so the next frame does not have to draw them again.
        self.show();
        self.setNeedsDisplay(false);
        let now = self.rows();
        let come = folders(&now);
        let at = |rows: &[(Item, f64)], account| rows.iter().find(|(item, _)| *item == Item::Account(account)).map(|(_, y)| *y);
        let mut cuts = vec![0.0, self.frame().size.height];
        cuts.extend(away.as_ref().and_then(|away| at(&now, away.0)).map(|y| y + ROW));
        cuts.extend(come.iter().flat_map(|(_, top, high)| [*top, top + high]));
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
        let part = |cut: &[f64]| {
            let (from, high) = (cut[0], cut[1] - cut[0]);
            let new = come.is_some_and(|(_, top, _)| top == from);
            // The folders that come move with their account, everything else with its own first line.
            let first = if new { come.map(|(account, ..)| Item::Account(account)) } else { now.iter().find(|(_, y)| *y >= from).map(|(item, _)| *item) };
            let y = |rows: &[(Item, f64)]| rows.iter().find(|(item, _)| Some(*item) == first).map(|(_, y)| *y);
            let by = y(&was).zip(y(&now)).map_or(0.0, |(was, now)| was - now);
            Slip { top: (from + by, from), high: (if new { 0.0 } else { high }, high), picture: picture(from, high) }
        };
        let mut parts: Vec<Slip> = cuts.windows(2).map(part).collect();
        if let Some((account, top, high, picture)) = away {
            parts.extend(at(&now, account).map(|y| Slip { top: (top, y + ROW), high: (high, 0.0), picture }));
        }
        state.lines.go(self, parts);
    }

    /// Goes to a place. As in Edison, the first click on an account opens its Inbox and its folders, and another one closes them again.
    pub fn choose(&self, place: Place) {
        let state = self.ivars();
        let again = state.chosen.replace(Some(place)) == Some(place);
        if !again {
            fade(self);
        }
        // The place that is chosen already is also the way out of a search.
        crate::with_window(|w| {
            if !again || !w.header.typed().is_empty() {
                w.go(place);
            }
        });
        if place.folder == Folder::Inbox && place.account.is_some() {
            let open = if again && state.open.get() == place.account { None } else { place.account };
            if state.open.get() != open {
                self.open(open);
            }
        }
    }

    /// The number beside a place. An Inbox has none (23 December 2026): what nobody has read stands at Unread, and the number there is how many
    /// lines that list has.
    pub fn number(&self, place: Place) -> Option<u32> {
        let counts = self.ivars().counts.borrow();
        match (place.folder, place.account) {
            (Folder::Unread, None) => Some(counts.iter().sum()),
            (Folder::Unread, Some(account)) => counts.get(usize::from(account)).copied(),
            _ => None,
        }
    }

    pub fn count(&self, counts: Unread) {
        *self.ivars().counts.borrow_mut() = counts;
        self.setNeedsDisplay(true);
    }

    fn look(&self, accounts: &[Account]) -> Look {
        let state = self.ivars();
        let (chosen, open) = (state.chosen.get(), state.open.get());
        let line = |(n, (item, y)): (usize, (Item, f64))| {
            let account = if let Item::Account(id) = item { accounts.iter().find(|account| account.id == id) } else { None };
            // An open account shows its folders as lines of their own, and one of those is marked. A closed one stands for all of them.
            let mine = match item {
                Item::Account(id) => open != Some(id) && chosen.is_some_and(|place| place.account == Some(id)),
                _ => chosen == Some(item.place()),
            };
            Line {
                y,
                behind: if mine { Behind::Chosen } else { state.touch.behind(n) },
                name: match (item, account) {
                    (Item::All, _) => "All Inboxes".into(),
                    (Item::Account(_), account) => account.map(|account| account.name.clone()).unwrap_or_default(),
                    (Item::Folder(Some(account), Folder::Label(number)), _) => label(account, number).map(|label| label.1).unwrap_or_default(),
                    (Item::Folder(_, folder), _) => folder.name().into(),
                },
                count: self.number(item.place()).filter(|n| *n > 0),
                color: account.map(|account| account.color).filter(|color| *color != settings::NO_COLOR),
                face: account.and_then(|account| crate::faces::face(&account.address, true)),
                open: if let Item::Account(id) = item { Some(open == Some(id)) } else { None },
                item,
            }
        };
        Look {
            theme: Worn::now(),
            icons: settings::with(|settings| settings.sidebar_icons),
            size: self.bounds().size,
            scale: tiles::dots(self),
            any: !accounts.is_empty(),
            lines: self.rows().into_iter().enumerate().map(line).collect(),
        }
    }
}

/// All that a line looks like.
#[derive(Clone, PartialEq)]
struct Line {
    item: Item,
    y: f64,
    behind: Behind,
    name: String,
    count: Option<u32>,
    /// Only for an account: whether its folders are in sight.
    open: Option<bool>,
    color: Option<u32>,
    face: Option<Face>,
}

/// All that the sidebar looks like, so that any thread can draw it, and only the lines that changed are drawn again.
#[derive(Clone, PartialEq)]
struct Look {
    theme: Worn,
    icons: bool,
    size: NSSize,
    scale: f64,
    /// There are accounts, which have a heading.
    any: bool,
    lines: Vec<Line>,
}

impl Look {
    /// Whether something between two heights is not as it was.
    fn differs(&self, was: &Self, area: &Range<f64>) -> bool {
        (&self.theme, self.icons, self.size, self.scale, self.any, self.lines.len()) != (&was.theme, was.icons, was.size, was.scale, was.any, was.lines.len())
            || self.lines.iter().zip(&was.lines).any(|(now, was)| now != was && [now, was].iter().any(|line| line.y < area.end && line.y + ROW > area.start))
    }

    /// Nothing is drawn behind the rows, so that the material of the sidebar shows.
    fn draw(&self, pen: &Pen, dirty: NSRect) {
        let (t, wide) = (self.theme.wear(), self.size.width);
        if self.any {
            pen.text(&t.tag, &t.grey, "Accounts", 20.0, HEADING, 14.0, wide - 40.0);
        }
        for line in &self.lines {
            let y = line.y;
            if y + ROW <= dirty.origin.y || y >= dirty.origin.y + dirty.size.height {
                continue;
            }
            let mine = line.behind == Behind::Chosen;
            line.behind.draw(pen, t, rect(10.0, y, wide - 20.0, ROW), 9.0);
            let mut left = 46.0;
            // On paper only the place that is open has a colour.
            let tint = if t.paper && !mine { &t.grey } else { &t.accent };
            match line.item {
                Item::All => pen.icon(&t.icons.inboxes, 20.0, y + 7.0, 18.0, tint),
                Item::Account(_) => {
                    let own = line.color.map_or_else(|| t.accent.clone(), |color| crate::draw::account(color, t.dark));
                    // The ring keeps the colour that tells the accounts apart.
                    match &line.face {
                        Some(face) => pen.face(face, rect(18.0, y + 5.0, 22.0, 22.0), &own),
                        None => pen.icon(&t.icons.person, 20.0, y + 7.0, 18.0, &own),
                    }
                }
                Item::Folder(account, folder) => {
                    let i = &t.icons;
                    let icon = match folder {
                        Folder::Inbox => &i.inbox,
                        Folder::Sent => &i.sent,
                        Folder::Subscriptions => &i.lists,
                        Folder::Today => &i.today,
                        Folder::Unread => &i.unread,
                        Folder::Flagged => &i.flag,
                        Folder::Pinned => &i.pin,
                        Folder::Snoozed => &i.snoozed,
                        Folder::Drafts => &i.drafts,
                        Folder::Spam => &i.spam,
                        Folder::Trash => &i.trash,
                        Folder::Label(_) => &i.label,
                    };
                    // The folders of an account are set in under its name.
                    left = if account.is_some() { 38.0 } else { 20.0 };
                    if self.icons {
                        pen.icon(icon, left, y + 7.0, 18.0, tint);
                        left += 26.0;
                    }
                }
            }
            // The name takes all the room that its count leaves.
            let mut end = wide - 20.0;
            if let Some(n) = line.count {
                let n = n.to_string();
                pen.text_right(&t.count, &t.grey, &n, end, y + 9.0, 14.0);
                end -= t.count.width(&n) + 8.0;
            }
            // The arrow says that there are folders behind the name. With many accounts it is in the way, so a closed one has it only under the pointer.
            if let Some(open) = line.open.filter(|open| *open || line.behind != Behind::Nothing) {
                pen.icon(if open { &t.icons.below } else { &t.icons.next }, wide - 32.0, y + 10.0, 12.0, &t.grey);
                end = wide - ARROW - 2.0;
            }
            pen.text(if mine { &t.chosen } else { &t.side }, &t.text, &line.name, left, y + 7.5, 17.0, end - left);
        }
    }
}
