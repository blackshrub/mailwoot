//! The column on the left: new mail and refresh, which stay in place, and under them every account with its unread count.
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSScrollView, NSScrollerStyle, NSView};
use objc2_foundation::{NSPoint, NSRect};

use crate::draw::{Pen, rect, rgb, rgba, themed};
use crate::sample::{ACCOUNTS, OPEN_ACCOUNT};

pub const WIDTH: f64 = 250.0;
/// Everything above "All Inboxes" stays when the accounts scroll.
const TOP: f64 = 74.0;
const ROW: f64 = 36.0;
const ACCOUNTS_FROM: f64 = 135.0 - TOP;
const FOLDERS: usize = 9;

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailSidebar"]
    pub struct Sidebar;

    impl Sidebar {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(pen) = Pen::current() else { return };
            themed(|t| {
                pen.fill(self.bounds(), &t.white);
                let pill = rect(13.0, 30.0, 116.0, 33.0);
                pen.shadowed(1.0, 5.0, &rgba(0, 0.2), || pen.round(pill, 16.5, &t.white));
                pen.icon(&t.icons.pencil, 26.0, 36.5, 20.0, &t.accent);
                pen.text(&t.compose, &t.accent, "Compose", 53.0, 39.0, 15.0, 70.0);
                pen.icon(&t.icons.refresh, 210.0, 35.0, 24.0, &t.light);
            });
        }
    }
);

impl Sidebar {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![Self::alloc(mtm), initWithFrame: rect(frame.origin.x, frame.origin.y, WIDTH, frame.size.height)] };
        let high = ACCOUNTS_FROM + ROW * (ACCOUNTS.len() + FOLDERS) as f64 + 10.0;
        // SAFETY: the usual way to make a view.
        let places: Retained<Places> = unsafe { msg_send![Places::alloc(mtm), initWithFrame: rect(0.0, 0.0, WIDTH, high)] };
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(0.0, TOP, WIDTH, frame.size.height - TOP));
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setHasVerticalScroller(true);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setDrawsBackground(false);
        scroll.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);
        scroll.setDocumentView(Some(&places));
        this.addSubview(&scroll);
        this
    }
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailPlaces"]
    struct Places;

    impl Places {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(pen) = Pen::current() else { return };
            themed(|t| {
                pen.fill(self.bounds(), &t.white);
                let count = |n: u32, y: f64| {
                    if n > 0 {
                        pen.text_right(&t.count, &t.light, &n.to_string(), 234.0, y + 12.0, 14.0);
                    }
                };
                let all = 78.0 - TOP;
                pen.disc(rect(19.0, all + 10.0, 18.0, 18.0), &t.accent);
                pen.icon(&t.icons.email, 22.0, all + 13.0, 12.0, &t.white);
                pen.text(&t.preview, &t.grey, "All Inboxes", 49.0, all + 10.0, 17.0, 160.0);
                count(ACCOUNTS.iter().map(|a| a.unread).sum(), all);
                pen.fill(rect(30.0, 124.0 - TOP, 220.0, 1.0), &t.line);

                let mut y = ACCOUNTS_FROM;
                for (n, account) in ACCOUNTS.iter().enumerate() {
                    pen.fill(rect(12.0, y + 8.0, 2.0, 22.0), &rgb(account.color));
                    pen.disc(rect(19.0, y + 10.0, 18.0, 18.0), &rgb(0xa0c3ff));
                    pen.disc(rect(24.5, y + 13.0, 7.0, 7.0), &rgb(0x4374e0));
                    pen.round(rect(22.0, y + 21.0, 12.0, 6.0), 3.0, &rgb(0x4374e0));
                    pen.text(&t.preview, &t.grey, account.name, 49.0, y + 10.0, 17.0, 168.0);
                    count(account.unread, y);
                    y += ROW;
                    if n != OPEN_ACCOUNT {
                        continue;
                    }
                    let i = &t.icons;
                    let folders: [(_, _, _); FOLDERS] = [
                        (&i.inbox, "Inbox", 3), (&i.today, "Today", 1), (&i.unread, "Unread", 3), (&i.flag, "Flagged", 0), (&i.pin, "Pinned", 0),
                        (&i.snoozed, "Snoozed", 0), (&i.drafts, "Drafts", 16), (&i.spam, "Spam", 61), (&i.trash, "Trash", 0),
                    ];
                    for (icon, name, number) in folders {
                        pen.icon(icon, 31.0, y + 10.0, 18.0, &t.place);
                        pen.text(&t.preview, &t.grey, name, 61.0, y + 10.0, 17.0, 150.0);
                        count(number, y);
                        y += ROW;
                    }
                }
            });
        }
    }
);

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
