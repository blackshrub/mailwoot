//! The column on the left: new mail and refresh, which stay in place, and under them every account with its unread count.
use std::cell::{Cell, RefCell};

use engine::place::Folder;
use engine::store::Account;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSEvent, NSScrollView, NSScrollerStyle, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::draw::{Pen, rect, rgb, rgba, themed};
use crate::mails::{Counts, Place, START};
use crate::tiles;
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
                    pen.shadowed(1.0, 5.0, &rgba(0, 0.2), || pen.round(pill, 16.5, &t.white));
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
    }
);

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
        this.fit();
        this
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
                        pen.icon(&t.icons.email, 22.0, y + 13.0, 12.0, &t.white);
                        pen.text(font, color, "All Inboxes", 49.0, y + 9.0, 17.0, 160.0);
                        count(Some(&counts.unread.iter().sum()), y);
                    }
                    Item::Account(id) => {
                        let Some(account) = accounts.iter().find(|a| a.id == id) else { continue };
                        pen.fill(rect(12.0, y + 8.0, 2.0, 22.0), &rgb(account.color));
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
                        };
                        // The folders of an account are set in under its name.
                        let (x, listed, numbers): (_, &[Folder], _) =
                            if account.is_some() { (31.0, &Folder::LISTED, &counts.open) } else { (19.0, &Folder::GATHERED, &counts.gathered) };
                        pen.icon(icon, x, y + 10.0, 18.0, if mine { &t.accent } else { &t.place });
                        pen.text(font, color, folder.name(), x + 30.0, y + 9.0, 17.0, 150.0);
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
