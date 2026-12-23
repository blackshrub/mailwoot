//! The column on the left: the places of all accounts together, and under them every account, each with its unread count.
use std::cell::{Cell, RefCell};

use engine::changes::Action;
use engine::place::Folder;
use engine::store::Account;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSDragOperation, NSDraggingInfo, NSEvent, NSMenu, NSMenuItem, NSScrollView, NSScrollerStyle, NSView};
use objc2_foundation::{NSArray, NSRect, NSSize, NSString};

use crate::deed::{self, Deed};
use crate::draw::{Pen, rect, themed};
use crate::mails::{Counts, Place, START};
use crate::{settings, tiles};
use crate::touch::{Touch, fade};

pub const WIDTH: f64 = 232.0;
const ROW: f64 = 32.0;
/// Where the rows start, and where the heading over the accounts stands.
const ALL: f64 = 4.0;
const HEADING: f64 = ALL + ROW * (1 + Folder::GATHERED.len()) as f64 + 14.0;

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

    /// The places in a view that scrolls. macOS puts the material of a sidebar behind them.
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> (Retained<NSScrollView>, Retained<Self>) {
        let this = Self::alloc(mtm).set_ivars(PlacesState { chosen: Cell::new(Some(START)), ..PlacesState::default() });
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, frame.size.width, ROW)] };
        Touch::watch(&this);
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
        let (item, _) = self.rows().into_iter().nth(self.at(event)?)?;
        let (account, label) = match item {
            Item::Account(account) | Item::Folder(Some(account), Folder::Inbox) => (account, None),
            Item::Folder(Some(account), Folder::Label(label)) => (account, Some(label)),
            _ => return None,
        };
        let menu = NSMenu::new(self.mtm());
        let mut names = vec![("New Label\u{2026}", sel!(newLabel:))];
        if label.is_some() {
            names.extend([("Rename Label\u{2026}", sel!(editLabel:)), ("Delete Label\u{2026}", sel!(deleteLabel:))]);
        } else {
            names.push(("Account Settings\u{2026}", sel!(showAccount:)));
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

    pub fn fit(&self) {
        let end = self.rows().last().map_or(0.0, |(_, y)| y + ROW + 10.0);
        self.setFrameSize(NSSize::new(self.frame().size.width, end));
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

    /// How much is unread in an Inbox, or in all of them.
    pub fn unread(&self, place: Place) -> Option<u32> {
        let counts = self.ivars().counts.borrow();
        match (place.folder, place.account) {
            (Folder::Inbox | Folder::Unread, None) => Some(counts.unread.iter().sum()),
            (Folder::Inbox, Some(account)) => counts.unread.get(usize::from(account)).copied(),
            _ => None,
        }
    }

    pub fn count(&self, counts: Counts) {
        *self.ivars().counts.borrow_mut() = counts;
        self.setNeedsDisplay(true);
    }

    /// Nothing is drawn behind the rows, so that the material of the sidebar shows.
    fn draw(&self, pen: &Pen, dirty: NSRect, accounts: &[Account]) {
        let counts = self.ivars().counts.borrow();
        let (icons, all_counts) = settings::with(|settings| (settings.sidebar_icons, settings.show_unread_for_all));
        let wide = self.bounds().size.width;
        themed(|t| {
            if !accounts.is_empty() {
                pen.text(&t.tag, &t.grey, "Accounts", 20.0, HEADING, 14.0, wide - 40.0);
            }
            let count = |n: Option<&u32>, y: f64| {
                if let Some(n) = n.filter(|n| **n > 0) {
                    pen.text_right(&t.count, &t.grey, &n.to_string(), wide - 20.0, y + 9.0, 14.0);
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
                let behind = rect(10.0, y, wide - 20.0, ROW);
                if mine {
                    pen.round(behind, 9.0, &t.idle);
                } else {
                    self.ivars().touch.draw(pen, t, n, behind, 9.0);
                }
                let font = if mine { &t.chosen } else { &t.side };
                match item {
                    Item::All => {
                        pen.icon(&t.icons.inboxes, 20.0, y + 7.0, 18.0, &t.accent);
                        pen.text(font, &t.text, "All Inboxes", 46.0, y + 7.5, 17.0, wide - 100.0);
                        count(Some(&counts.unread.iter().sum()), y);
                    }
                    Item::Account(id) => {
                        let Some(account) = accounts.iter().find(|a| a.id == id) else { continue };
                        let own = if account.color == settings::NO_COLOR { t.accent.clone() } else { crate::draw::account(account.color, t.dark) };
                        pen.icon(&t.icons.person, 20.0, y + 7.0, 18.0, &own);
                        pen.text(font, &t.text, &account.name, 46.0, y + 7.5, 17.0, wide - 100.0);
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
                            if account.is_some() { (38.0, &Folder::LISTED, &counts.open) } else { (20.0, &Folder::GATHERED, &counts.gathered) };
                        let mut left = x;
                        if icons {
                            pen.icon(icon, x, y + 7.0, 18.0, &t.accent);
                            left += 26.0;
                        }
                        let name = if let (Folder::Label(number), Some(account)) = (folder, account) { label(account, number).map(|label| label.1).unwrap_or_default() } else { folder.name().into() };
                        pen.text(font, &t.text, &name, left, y + 7.5, 17.0, wide - 54.0 - left);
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
