//! The column on the left: new mail and refresh, which stay in place, and under them every account with its unread count.
use std::cell::{Cell, RefCell};

use engine::changes::Action;
use engine::place::Folder;
use engine::store::Account;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSDragOperation, NSDraggingInfo, NSEvent, NSMenu, NSMenuItem, NSScrollView, NSScrollerStyle, NSView};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString};

use crate::deed::{self, Deed};
use crate::draw::{Pen, rect, rgb, themed};
use crate::mails::{Counts, Place, START};
use crate::{settings, tiles};
use crate::touch::{Touch, fade};

pub const WIDTH: f64 = 250.0;
/// Everything above "All Inboxes" stays when the accounts scroll.
const TOP: f64 = 74.0;
const ROW: f64 = 36.0;
const ALL: f64 = 78.0 - TOP;
/// The line between what gathers all accounts and the accounts.
const LINE: f64 = ALL + ROW * (1 + Folder::GATHERED.len()) as f64 + 10.0;

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailSidebar"]
    #[ivars = Touch]
    pub struct Sidebar;

    impl Sidebar {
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
            tiles::show(self, self.bounds(), true, &|pen, _| {
                themed(|t| {
                    pen.fill(self.bounds(), &t.white);
                    let pill = rect(13.0, 30.0, 116.0, 33.0);
                    pen.shadowed(1.0, 5.0, &t.pill_shade, || pen.round(pill, 16.5, if t.dark { &t.pill } else { &t.white }));
                    self.ivars().draw(pen, t, COMPOSE, pill, 16.5);
                    self.ivars().draw(pen, t, REFRESH, rect(206.0, 31.0, 32.0, 32.0), 8.0);
                    pen.icon(&t.icons.pencil, 26.0, 36.5, 20.0, &t.accent);
                    pen.text(&t.compose, &t.accent, "Compose", 53.0, 39.0, 15.0, 70.0);
                    pen.icon(&t.icons.refresh, 210.0, 35.0, 24.0, &t.light);
                });
            });
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.ivars().over(self, self.at(event));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().over(self, None);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().down(self, self.at(event));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            match self.ivars().up(self, self.at(event)) {
                Some(COMPOSE) => crate::composer::open(crate::composer::Start::New),
                // The same as coming back to the window: all accounts are asked now.
                Some(REFRESH) => crate::with_mails(|mails| mails.tell(Event::Front(true))),
                _ => {}
            }
        }
    }
);

const COMPOSE: usize = 0;
const REFRESH: usize = 1;

impl Sidebar {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> (Retained<Self>, Retained<Places>) {
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe {
            msg_send![super(Self::alloc(mtm).set_ivars(Touch::default())), initWithFrame: rect(frame.origin.x, frame.origin.y, WIDTH, frame.size.height)]
        };
        Touch::watch(&this);
        let places = Places::new(mtm);
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(0.0, TOP, WIDTH, frame.size.height - TOP));
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setHasVerticalScroller(true);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setDrawsBackground(false);
        scroll.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);
        scroll.setDocumentView(Some(&places));
        this.addSubview(&scroll);
        (this, places)
    }
}

impl Sidebar {
    fn at(&self, event: &NSEvent) -> Option<usize> {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        match at.x {
            _ if !(28.0..66.0).contains(&at.y) => None,
            13.0..129.0 => Some(COMPOSE),
            204.0..240.0 => Some(REFRESH),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct PlacesState {
    touch: Touch,
    /// The account that shows its folders.
    open: Cell<Option<u16>>,
    chosen: Cell<Option<Place>>,
    counts: RefCell<Counts>,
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
            crate::with_mails(|mails| tiles::show(self, self.bounds(), true, &|pen, dirty| self.draw(pen, dirty, &mails.accounts.borrow())));
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.ivars().touch.over(self, self.at(event));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().touch.over(self, None);
        }

        /// As in every list of macOS the choice is made when the button goes down.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let at = self.at(event);
            self.ivars().touch.down(self, at);
            if let Some((item, _)) = at.and_then(|n| self.rows().into_iter().nth(n)) {
                self.choose(item.place());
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
    let text = "The label comes off all its mails, at Gmail and on this Mac. The mails themselves stay. This cannot be taken back.";
    crate::ask(&format!("Delete the label \"{name}\"?"), text, &["Delete".into()], move |_| {
        crate::with_window(|w| if w.place().folder == Folder::Label(number) { w.places.choose(Place { account: Some(account), folder: Folder::Inbox }) });
        crate::with_mails(|mails| mails.tell(Event::Label(account, Some(gmail.clone()), None)));
    });
}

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

impl Places {
    fn at(&self, event: &NSEvent) -> Option<usize> {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        self.rows().iter().position(|(_, y)| (*y..y + ROW).contains(&at.y))
    }

    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PlacesState { chosen: Cell::new(Some(START)), ..PlacesState::default() });
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, WIDTH, ROW)] };
        Touch::watch(&this);
        this.registerForDraggedTypes(&NSArray::from_retained_slice(&[NSString::from_str(crate::list::DRAG)]));
        this.fit();
        this
    }

    fn menu_at(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
        let (item, _) = self.rows().into_iter().nth(self.at(event)?)?;
        let (account, label) = match item {
            Item::Account(account) | Item::Folder(Some(account), Folder::Inbox) => (account, None),
            Item::Folder(Some(account), Folder::Label(label)) => (account, Some(label)),
            _ => return None,
        };
        let menu = NSMenu::new(self.mtm());
        let mut names = vec![("New Label...", sel!(newLabel:))];
        if label.is_some() {
            names.extend([("Rename Label...", sel!(editLabel:)), ("Delete Label...", sel!(deleteLabel:))]);
        } else {
            names.push(("Account Settings...", sel!(showAccount:)));
        }
        for (name, action) in names {
            // SAFETY: the methods exist in this class and take the item, and any object may be kept with one.
            unsafe {
                let item = NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(self.mtm()), &NSString::from_str(name), Some(action), &NSString::new());
                item.setTarget(Some(self));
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
        crate::with_mails(|all| account = all.flags(&mails).2);
        let place = item.place();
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
            Folder::Today | Folder::Drafts | Folder::Sent => return None,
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
                self.scrollRectToVisible(rect(0.0, *y, WIDTH, ROW));
            }
        }
    }

    /// Every line and where it starts.
    fn rows(&self) -> Vec<(Item, f64)> {
        let mut rows = vec![(Item::All, ALL)];
        rows.extend((1..).zip(Folder::GATHERED).map(|(n, folder)| (Item::Folder(None, folder), ALL + ROW * f64::from(n))));
        let mut y = LINE + 11.0;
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

    pub fn fit(&self) {
        let end = self.rows().last().map_or(0.0, |(_, y)| y + ROW + 10.0);
        self.setFrameSize(NSSize::new(WIDTH, end));
        self.setNeedsDisplay(true);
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
            if state.open.replace(open) != open {
                state.counts.borrow_mut().open.clear();
                self.fit();
                // Asked after the list, which must not wait for this.
                crate::with_mails(|mails| mails.counts(open));
            }
        }
    }

    pub fn count(&self, counts: Counts) {
        *self.ivars().counts.borrow_mut() = counts;
        self.setNeedsDisplay(true);
    }

    fn draw(&self, pen: &Pen, dirty: NSRect, accounts: &[Account]) {
        let counts = self.ivars().counts.borrow();
        let (icons, all_counts) = settings::with(|settings| (settings.sidebar_icons, settings.show_unread_for_all));
        themed(|t| {
            pen.fill(self.bounds(), &t.white);
            pen.fill(rect(30.0, LINE, 220.0, 1.0), &t.line);
            let count = |n: Option<&u32>, y: f64| {
                if let Some(n) = n.filter(|n| **n > 0) {
                    pen.text_right(&t.count, &t.light, &n.to_string(), 234.0, y + 12.0, 14.0);
                }
            };
            let chosen = self.ivars().chosen.get();
            // An open account shows its Inbox as a line of its own, and that one is marked.
            let open = self.ivars().open.get();
            for (n, (item, y)) in self.rows().into_iter().enumerate() {
                if y + ROW <= dirty.origin.y || y >= dirty.origin.y + dirty.size.height {
                    continue;
                }
                let mine = chosen == Some(item.place()) && !matches!(item, Item::Account(id) if open == Some(id));
                let behind = rect(8.0, y + 2.0, WIDTH - 16.0, ROW - 4.0);
                if mine {
                    pen.round(behind, 8.0, &t.selected);
                } else {
                    self.ivars().touch.draw(pen, t, n, behind, 8.0);
                }
                let (font, color) = if mine { (&t.chosen, &t.text) } else { (&t.side, &t.grey) };
                match item {
                    Item::All => {
                        pen.disc(rect(19.0, y + 10.0, 18.0, 18.0), &t.accent);
                        pen.icon(&t.icons.email, 22.0, y + 13.0, 12.0, &t.on_accent);
                        pen.text(font, color, "All Inboxes", 49.0, y + 9.0, 17.0, 160.0);
                        count(Some(&counts.unread.iter().sum()), y);
                    }
                    Item::Account(id) => {
                        let Some(account) = accounts.iter().find(|a| a.id == id) else { continue };
                        if account.color != settings::NO_COLOR {
                            pen.fill(rect(12.0, y + 8.0, 2.0, 22.0), &rgb(account.color));
                        }
                        pen.disc(rect(19.0, y + 10.0, 18.0, 18.0), &rgb(0xa0c3ff));
                        pen.disc(rect(24.5, y + 13.0, 7.0, 7.0), &rgb(0x4374e0));
                        pen.round(rect(22.0, y + 21.0, 12.0, 6.0), 3.0, &rgb(0x4374e0));
                        pen.text(font, color, &account.name, 49.0, y + 9.0, 17.0, 168.0);
                        count(counts.unread.get(usize::from(id)), y);
                    }
                    Item::Folder(account, folder) => {
                        let i = &t.icons;
                        let icon = match folder {
                            Folder::Inbox => &i.inbox,
                            Folder::Sent => &i.sent,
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
                        let (x, listed, numbers): (_, &[Folder], _) =
                            if account.is_some() { (31.0, &Folder::LISTED, &counts.open) } else { (19.0, &Folder::GATHERED, &counts.gathered) };
                        let mut left = x;
                        if icons {
                            pen.icon(icon, x, y + 10.0, 18.0, if mine { &t.accent } else { &t.place });
                            left += 30.0;
                        }
                        let name = if let (Folder::Label(number), Some(account)) = (folder, account) { label(account, number).map(|label| label.1).unwrap_or_default() } else { folder.name().into() };
                        pen.text(font, color, &name, left, y + 9.0, 17.0, 205.0 - left);
                        if !all_counts && folder != Folder::Inbox {
                            continue;
                        }
                        count(listed.iter().position(|f| *f == folder).and_then(|n| numbers.get(n)), y);
                    }
                }
            }
        });
    }
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailSidebarShadow"]
    pub struct Shadow;

    impl Shadow {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            if let Some(pen) = Pen::current() {
                pen.gradient(self.bounds(), 0, (0, 0.0), false, true, 0.07);
            }
        }

        /// Clicks go to the list underneath.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _at: NSPoint) -> Option<Retained<NSView>> {
            None
        }
    }
);

impl Shadow {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        // SAFETY: the usual way to make a view.
        unsafe { msg_send![Self::alloc(mtm), initWithFrame: frame] }
    }
}
